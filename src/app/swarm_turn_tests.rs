//! Tasks that wait for each other's slots, with real panes and pages (see
//! `teardown_tests`): what the command of each is told, and which page is whose.

use super::teardown_tests::Held;
use super::*;
use crate::swarm::{Gate, Outcome, Plan, RunId, Scenario, SessionId, Setup, Storage};
use browsing::{Command, Driver};

const URL: &str = "https://docs.nyx.test/";

/// A run of one task at a time.
pub(super) struct Suite {
    pub(super) held: Held,
    pub(super) run: RunId,
    /// Of the sessions it adds from now on.
    pub(super) storage: Storage,
}

impl Suite {
    pub(super) fn new() -> Suite {
        let mut held = Held::new();
        let terminal = held.terminal();
        let (run, _) = held.swarm.start(terminal, "suite", Plan { jobs: 1, ..Plan::default() }, held.now).unwrap();
        Suite { held, run, storage: Storage::default() }
    }

    pub(super) fn adds(&mut self, name: &str, after: &[&str]) -> SessionId {
        let scenario = Scenario { after: after.iter().map(|n| n.to_string()).collect(), ..Scenario::default() };
        self.held.swarm.create(self.run, name, (Setup { storage: self.storage, ..Setup::default() }, scenario), Ok(()), self.held.now).unwrap().0.session
    }

    /// The first `open` of `session`, as `App::session_request` takes it: its
    /// ticket.
    pub(super) fn opens(&mut self, session: SessionId, waits: u64) -> u64 {
        let now = self.held.now;
        if self.held.teardown().asks(session, now) == Gate::Goes {
            let page = self.held.session_page(self.held.swarm.live(session).unwrap());
            return self.held.command(page, Command::Open(URL.into()));
        }
        let ticket = self.held.holds(session);
        let queued = Queued { ticket, terminal: 0, name: "claude".into(), command: Command::Open(URL.into()), timeout: None, until: now + Duration::from_secs(waits) };
        self.held.line.hold(session, queued);
        ticket
    }

    /// What `App::swarm_time` does, `seconds` later: the sessions that go on.
    pub(super) fn turn(&mut self, seconds: u64) -> Vec<SessionId> {
        self.held.now += Duration::from_secs(seconds);
        let now = self.held.now;
        let turn = self.held.teardown().turn(now);
        let mut went = Vec::new();
        for (session, queued) in turn.go {
            let page = self.held.session_page(self.held.swarm.live(session).unwrap());
            self.held.tickets.goes_to(queued.ticket, page);
            self.held.carry_out(page, queued.ticket, queued.command);
            went.push(session);
        }
        let _ = self.held.close(&turn.close);
        went
    }

    pub(super) fn ends(&mut self, session: SessionId, outcome: Outcome) {
        let now = self.held.now;
        assert!(self.held.teardown().end_attempt(session, (outcome, None), now).is_some());
    }

    pub(super) fn said(&mut self, ticket: u64) -> String {
        let [said] = self.held.said([ticket]);
        said
    }
}

#[test]
fn a_command_that_waited_goes_to_a_page_of_its_own_under_its_ticket() {
    type Ends = fn(&mut Suite, SessionId);
    let ways: [(&str, Ends); 4] = [
        ("passed", |suite, a| suite.ends(a, Outcome::Passed)),
        ("failed", |suite, a| suite.ends(a, Outcome::Failed)),
        ("closed by hand", |suite, a| {
            let page = suite.held.swarm.page(a).unwrap();
            let _ = suite.held.close(&[page]);
        }),
        ("too long", |suite, _| suite.held.now += Duration::from_secs(600)),
    ];
    for (way, ends) in ways {
        let mut suite = Suite::new();
        let [a, b, c] = ["a", "b", "c"].map(|name| suite.adds(name, &[]));
        let tickets = [a, b, c].map(|session| suite.opens(session, 5000));
        assert_eq!(suite.held.said(tickets), [format!("pending {}", tickets[0]), format!("queued {}", tickets[1]), format!("queued {}", tickets[2])]);
        assert!(suite.turn(0).is_empty() && suite.held.swarm.page(b).is_none());

        ends(&mut suite, a);
        assert_eq!(suite.turn(0), [b], "{way}");
        assert_eq!((suite.said(tickets[1]), suite.said(tickets[2])), (format!("pending {}", tickets[1]), format!("queued {}", tickets[2])), "{way}");
        let page = suite.held.swarm.page(b).unwrap();
        assert_eq!(suite.held.web(page).session.as_ref().unwrap().session, b);
        assert_eq!(suite.held.tickets.waiting(page), 1);
        suite.ends(b, Outcome::Passed);
        assert_eq!(suite.turn(0), [c], "{way}");
    }
}

#[test]
fn a_command_that_waits_in_vain_is_told_why() {
    let mut suite = Suite::new();
    let (login, cart, pay) = (suite.adds("login", &[]), suite.adds("cart", &["login"]), suite.adds("pay", &["cart"]));
    suite.opens(login, 5000);
    let (carts, pays) = (suite.opens(cart, 5000), suite.opens(pay, 5000));
    suite.ends(login, Outcome::Failed);
    assert!(suite.turn(0).is_empty());
    assert_eq!(suite.said(carts), "error  session blocked: s_cart takes no commands, as s_login had to pass first, and ended as failed");
    assert_eq!(suite.said(pays), "error  session blocked: s_pay takes no commands, as s_cart had to pass first, and ended as blocked");
}

#[test]
fn a_wait_that_is_over_did_nothing_and_the_task_keeps_its_place() {
    let mut suite = Suite::new();
    let [a, b, c] = ["a", "b", "c"].map(|name| suite.adds(name, &[]));
    suite.opens(a, 5000);
    let (waits, last) = (suite.opens(b, 60), suite.opens(c, 5000));
    assert!(suite.turn(59).is_empty());
    assert_eq!(suite.said(waits), format!("queued {waits}"));
    assert!(suite.turn(1).is_empty());
    assert_eq!(suite.said(waits), "queued  1 of 1 at a time are running: nothing was done, and the task keeps its place; send the same again");
    let again = suite.opens(b, 60);
    suite.ends(a, Outcome::Passed);
    assert_eq!(suite.turn(0), [b]);
    assert_eq!((suite.said(again), suite.said(last)), (format!("pending {again}"), format!("queued {last}")));
}

/// The one it sent before is over then, also when the slot came in between.
#[test]
fn the_last_open_of_a_task_is_the_one_that_counts() {
    let mut suite = Suite::new();
    let [a, b, c] = ["a", "b", "c"].map(|name| suite.adds(name, &[]));
    suite.opens(a, 5000);
    let after_it = "cancelled  before it was sent to the page: the session sent another one after it";
    let (first, second) = (suite.opens(b, 60), suite.opens(b, 60));
    assert_eq!((suite.said(first), suite.said(second)), (after_it.into(), format!("queued {second}")));
    // The slot is free, and `turn` has not given it away yet.
    suite.ends(a, Outcome::Passed);
    let third = suite.opens(b, 60);
    assert_eq!((suite.said(second), suite.said(third)), (after_it.into(), format!("pending {third}")));
    assert!(!suite.held.line.has(b) && suite.held.line.due().is_none());
    assert!(suite.turn(0).is_empty());
    let page = suite.held.swarm.page(b).unwrap();
    assert_eq!(suite.held.tickets.waiting(page), 1);
    suite.ends(b, Outcome::Passed);
    suite.opens(c, 60);
    assert!(suite.held.swarm.page(c).is_some());
}

/// Its run took too long for it to have a turn: that is no failure of its own.
#[test]
fn what_waits_when_the_time_of_its_run_ends_is_blocked() {
    let mut suite = Suite::new();
    let [a, b] = ["a", "b"].map(|name| suite.adds(name, &[]));
    suite.opens(a, 5000);
    let waits = suite.opens(b, 5000);
    // `a` is over by then as well.
    suite.held.now += Duration::from_secs(3600);
    suite.turn(0);
    let state = |suite: &Suite, session| suite.held.swarm.live(session).unwrap_err().to_string();
    assert_eq!(state(&suite, a), "session closed: s_a has ended as timed-out (the 3600 s of its run are over)");
    assert_eq!(state(&suite, b), "session blocked: s_b takes no commands, as the 3600 s of its run are over, and its turn had not come");
    assert!(suite.said(waits).starts_with("cancelled  before it was sent to the page"));
}

/// Its shell was stopped, or its client is gone.
#[test]
fn a_command_nobody_asks_about_any_more_gets_no_slot() {
    let mut suite = Suite::new();
    let [a, b, c] = ["a", "b", "c"].map(|name| suite.adds(name, &[]));
    suite.opens(a, 5000);
    let (gone, stays) = (suite.opens(b, 5000), suite.opens(c, 5000));
    suite.held.now += Duration::from_secs(4);
    suite.said(stays);
    // As `App::web_time` does it.
    suite.held.now += Duration::from_secs(1);
    let now = suite.held.now;
    for (page, ticket) in suite.held.tickets.sweep(now) {
        if page.is_none() {
            assert_eq!(ticket, gone);
            assert_eq!(suite.held.line.forget(ticket), Some(b));
            suite.held.swarm.gives_up(b);
        }
    }
    suite.ends(a, Outcome::Passed);
    assert_eq!(suite.turn(0), [c]);
    assert!(suite.held.swarm.live(b).is_ok(), "it can still ask again");
}

#[test]
fn cancel_ends_the_wait_and_not_the_task() {
    let mut suite = Suite::new();
    let [a, b] = ["a", "b"].map(|name| suite.adds(name, &[]));
    suite.opens(a, 5000);
    let waits = suite.opens(b, 5000);
    let now = suite.held.now;
    assert_eq!(suite.held.teardown().cancel_commands(b, now).0, 1);
    assert_eq!(suite.said(waits), "cancelled  before it was sent to the page: the task had no page yet");
    suite.ends(a, Outcome::Passed);
    assert!(suite.turn(0).is_empty(), "nobody waits for it");
    suite.opens(b, 5000);
    assert!(suite.held.swarm.page(b).is_some());
}

#[test]
fn the_page_of_a_task_that_failed_stays_as_the_persons_and_one_that_passed_goes() {
    let mut suite = Suite::new();
    let [a, b] = ["a", "b"].map(|name| suite.adds(name, &[]));
    for (session, outcome, stays) in [(a, Outcome::Failed, true), (b, Outcome::Passed, false)] {
        let ticket = suite.opens(session, 5000);
        let page = suite.held.swarm.page(session).unwrap();
        suite.ends(session, outcome);
        assert!(suite.said(ticket).starts_with("cancelled  "));
        assert!(suite.turn(0).is_empty());
        assert_eq!(suite.held.panes.contains_key(&page), stays);
        if stays {
            assert_eq!(suite.held.web(page).page.view().driver, &Driver::Person);
        }
        assert_eq!(suite.held.swarm.page(session).is_some(), stays);
    }
    let now = suite.held.now;
    let _ = suite.held.teardown().close_run(suite.run, "its run was closed", now);
    let _ = suite.turn(0);
    assert!(suite.held.swarm.page(a).is_none(), "it goes with the run");
}

/// Each way the run itself ends.
#[test]
fn no_command_waits_on_when_its_run_is_over() {
    for closed in [true, false] {
        let mut suite = Suite::new();
        let [a, b] = ["a", "b"].map(|name| suite.adds(name, &[]));
        suite.opens(a, 5000);
        let waits = suite.opens(b, 50_000);
        if closed {
            let now = suite.held.now;
            assert_eq!(suite.held.teardown().close_run(suite.run, "its run was closed", now).0, 2);
            assert!(suite.turn(0).is_empty());
        } else {
            suite.ends(a, Outcome::Passed);
            suite.held.swarm.gives_up(b);
            assert!(suite.turn(3600).is_empty());
        }
        assert!(suite.said(waits).starts_with("cancelled  before it was sent to the page"), "{}", suite.said(waits));
        assert!(suite.held.swarm.live(b).is_err());
        assert_eq!(suite.held.line.due(), None);
    }
}

#[test]
fn what_a_command_does_goes_by_its_words() {
    use crate::swarm::Drove;
    let drove = |words: &[&str]| super::swarm::drove(&browsing::parse_command(&words.iter().map(|w| w.to_string()).collect::<Vec<_>>()).unwrap());
    for words in [&["open", URL, "--read"][..], &["read"], &["wait", "--quiet"], &["status"], &["shot", "/a.png"]] {
        assert_eq!(drove(words), Drove::Looks, "{words:?}");
    }
    for words in [&["click", "e4", "--until-text", "Done"][..], &["type", "e4", "a", "--read"], &["press", "Return"], &["back"], &["scroll"]] {
        assert_eq!(drove(words), Drove::Acts, "{words:?}");
    }
    use crate::webflow::{Does, Order, Step};
    for (looks, what) in [(false, Drove::Flow), (true, Drove::Looks)] {
        let order = Order { step: Step::new(Does::Wait), text: None, files: Vec::new(), looks };
        assert_eq!(super::swarm::drove(&Command::Flow(Box::new(order))), what);
    }
}
