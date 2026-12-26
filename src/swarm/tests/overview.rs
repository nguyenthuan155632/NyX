//! What the person is shown of the runs, and how often it is made.

use super::*;

/// A run with a task in each state, and what their pages look like.
struct Shown {
    swarm: Bench,
    run: RunId,
}

const LOGIN: u64 = 9;
const PAY: u64 = 10;
const FORM: u64 = 11;

fn look(pane: u64) -> Option<Look> {
    let page = Look { driver: "agent", agent: Some("claude · login".into()), doing: "click “Add”".into(), ..Look::default() };
    match pane {
        PAY => Some(Look { driver: "person", ..page }),
        FORM => Some(Look { asks: true, doing: "asks to submit the form with “Sign in”".into(), ..page }),
        _ => Some(page),
    }
}

impl Shown {
    fn new() -> Shown {
        let mut swarm = Bench::new();
        let (run, _) = swarm.starts(Plan { jobs: 3, ..Plan::default() });
        let asserts = vec![("one".to_string(), String::new()), ("two".to_string(), String::new())];
        let with = |asserts: &[(String, String)]| (WEBKIT, Scenario { asserts: asserts.to_vec(), ..Scenario::default() });
        for (name, page) in [("login", LOGIN), ("pay", PAY), ("form", FORM)] {
            let session = swarm.make(run, name, with(&asserts), Ok(())).unwrap().0.session;
            assert!(swarm.asks(session));
            swarm.page_opened(session, page);
        }
        let queued = swarm.adds(run, "search").0;
        assert!(!swarm.asks(queued));
        Shown { swarm, run }
    }

    fn view(&self) -> RunView {
        let mut all = self.swarm.overview(&[], look, self.swarm.now);
        assert_eq!(all.len(), 1);
        all.remove(0)
    }

    fn worker(&self, task: &str) -> WorkerView {
        self.view().workers.into_iter().find(|w| w.task == task).unwrap()
    }

    fn session(&self, task: &str) -> SessionId {
        self.worker(task).session
    }
}

#[test]
fn each_task_says_how_it_stands_and_what_it_is_at() {
    let mut shown = Shown::new();
    shown.swarm.passes_time(12);
    let view = shown.view();
    assert_eq!(view.counts, Counts { active: 3, asking: 1, yours: 1, queued: 1, ..Counts::default() });
    let of: Vec<_> = view.workers.iter().map(|w| (w.task.as_str(), w.stands, w.doing.as_str())).collect();
    assert_eq!(
        of,
        [
            ("login", Stands::Running, "click “Add”"),
            ("pay", Stands::Yours, "click “Add”"),
            ("form", Stands::Asking, "asks to submit the form with “Sign in”"),
            ("search", Stands::Queued, "3 of 3 at a time are running"),
        ]
    );
    let login = &view.workers[0];
    assert_eq!((login.reported, login.page, login.worker.as_str(), login.driver.as_deref()), ((0, 2), Some(LOGIN), "w1", Some("claude · login")));
    assert_eq!((login.ran, view.workers[3].ran), (Some(Duration::from_secs(12)), None), "one that waits takes no time yet");

    // What its helper says goes before what the page does, and a question before both.
    for task in ["login", "form"] {
        let session = shown.session(task);
        shown.swarm.takes(session, &Report::Step("Checking\nthe account".into()), None).unwrap();
    }
    let found = Report::Assert { id: "one".into(), expected: "1".into(), actual: "1".into(), holds: None };
    let login = shown.session("login");
    shown.swarm.takes(login, &found, None).unwrap();
    assert_eq!((shown.worker("login").doing.as_str(), shown.worker("login").reported), ("Checking the account", (1, 2)));
    assert_eq!(shown.worker("form").doing, "asks to submit the form with “Sign in”");
}

#[test]
fn one_that_was_cut_off_says_whether_that_had_reached_the_page() {
    use crate::browsing::{Cut, Sent};
    for (sent, told) in [(Sent::Yes, "had reached the page"), (Sent::No, "had not reached the page"), (Sent::Unsure, "may have reached the page")] {
        let mut shown = Shown::new();
        let (login, now) = (shown.session("login"), shown.swarm.now);
        let cut = Cut { command: "click e7 “Place order”".into(), sent, what: "e7 was already pressed".into() };
        assert!(shown.swarm.end(login, Outcome::Cancelled, Some("the person cancelled it".into()), Some(cut), now));
        let row = shown.worker("login");
        assert_eq!((row.stands, row.doing), (Stands::Over(Outcome::Cancelled), format!("the person cancelled it; cut off at click e7 “Place order”, which {told}")));
    }
}

#[test]
fn what_ended_is_counted_by_what_it_says_of_the_app_tested() {
    let mut counts = Counts::default();
    for outcome in Outcome::ALL {
        let mut shown = Shown::new();
        let login = shown.session("login");
        shown.swarm.ends(login, outcome);
        counts = counts.and(shown.view().counts);
    }
    assert_eq!((counts.passed, counts.failed, counts.undone), (1, 2, 3));
    assert_eq!(counts.told(), "6 needs you, 12 active, 6 queued, 2 failed, 1 passed, 3 not done");
    assert_eq!(Counts::default().told(), "no tasks yet");
}

#[test]
fn no_line_is_longer_than_a_line_whatever_was_reported() {
    let mut shown = Shown::new();
    let login = shown.session("login");
    shown.swarm.takes(login, &Report::Step("é".repeat(300)), None).unwrap();
    assert_eq!(shown.worker("login").doing.chars().count(), 201);
    let found = Report::Assert { id: "one".into(), expected: "x".repeat(1000), actual: "y\n".repeat(400), holds: Some(false) };
    shown.swarm.takes(login, &found, None).unwrap();
    let (outcome, why) = shown.swarm.outcome(login, None).unwrap();
    let now = shown.swarm.now;
    shown.swarm.end(login, outcome, why, None, now);
    let doing = shown.worker("login").doing;
    assert!(doing.chars().count() == 201 && !doing.contains('\n') && doing.starts_with("one: expected xxx"), "{doing}");
}

#[test]
fn a_closed_run_is_shown_only_to_who_asks_for_it() {
    let mut shown = Shown::new();
    let now = shown.swarm.now;
    shown.swarm.close_run(shown.run, now);
    assert!(shown.swarm.overview(&[], look, now).is_empty());
    let view = &shown.swarm.overview(&[shown.run], look, now)[0];
    assert_eq!((view.open, view.counts.active, view.counts.undone), (false, 0, 4));
}

#[test]
fn a_change_is_seen_by_its_number_and_a_look_is_none() {
    let mut shown = Shown::new();
    let before = shown.swarm.changes();
    let _ = (shown.view(), shown.swarm.sees(shown.run, look), shown.swarm.overdue(shown.swarm.now), shown.swarm.due());
    assert_eq!(shown.swarm.changes(), before);
    let (login, run, now) = (shown.session("login"), shown.run, shown.swarm.now);
    let mut last = before;
    let mut changed = |swarm: &Bench, what: &str| {
        assert_ne!(swarm.changes(), last, "{what}");
        last = swarm.changes();
    };
    shown.swarm.takes(login, &Report::Step("one".into()), None).unwrap();
    changed(&shown.swarm, "a report");
    shown.swarm.pause(run, Pauser::Person, true).unwrap();
    changed(&shown.swarm, "a pause");
    shown.swarm.ends(login, Outcome::Passed);
    changed(&shown.swarm, "an end");
    shown.swarm.adds(run, "more");
    changed(&shown.swarm, "a task");
    shown.swarm.close_run(run, now);
    changed(&shown.swarm, "a run that closes");
}

#[test]
fn a_burst_of_changes_is_shown_at_once_and_then_as_one() {
    let (mut pulse, start) = (Pulse::default(), Instant::now());
    assert_eq!(pulse.due(false, start), None, "nothing is asked for while nothing changes");
    let mut made = 0;
    // Eight helpers, a report of each every 10 ms, for a second.
    for ms in 0..1000 {
        let now = start + Duration::from_millis(ms);
        if ms % 10 == 0 {
            (0..8).for_each(|_| pulse.changed());
        }
        made += usize::from(pulse.beats(false, now));
        assert!(ms > 0 || made == 1, "the first is not kept waiting");
    }
    assert_eq!(made, 10);
    let after = start + Duration::from_millis(1000);
    assert!(pulse.beats(false, after + Duration::from_millis(100)), "the last change is not left out");
    assert_eq!(pulse.due(false, after + Duration::from_secs(9)), None);
}

#[test]
fn the_clock_ticks_once_a_second_and_only_while_it_is_in_sight() {
    let (mut pulse, start) = (Pulse::default(), Instant::now());
    let made = |pulse: &mut Pulse, from: u64, clock| (from..from + 5000).filter(|&ms| pulse.beats(clock, start + Duration::from_millis(ms))).count();
    assert_eq!(made(&mut pulse, 0, true), 5);
    assert_eq!(made(&mut pulse, 5000, false), 0);
}
