//! Who goes on when. No slot is ever lost: whatever ends a task gives it back.

use super::super::scenario::TASK_TIME;
use super::*;

/// A run of `jobs` at a time with the tasks `names`, whose helpers have not
/// asked for anything.
fn tasks<const N: usize>(jobs: usize, names: [&str; N]) -> (Bench, RunId, [SessionId; N]) {
    let mut swarm = Bench::new();
    let (run, _) = swarm.starts(Plan { jobs, ..Plan::default() });
    let made = names.map(|name| swarm.adds(run, name).0);
    (swarm, run, made)
}

fn waits(swarm: &Swarm, session: SessionId) -> String {
    swarm.waits_for(session).unwrap_or_default()
}

impl Bench {
    fn admits(&mut self) -> Vec<SessionId> {
        self.swarm.admit(self.now)
    }
}

#[test]
fn no_more_tasks_go_on_than_the_run_allows_and_the_next_is_the_one_that_came_first() {
    let (mut swarm, _, [a, b, c, d]) = tasks(2, ["a", "b", "c", "d"]);
    // Made last, and there first.
    assert!(swarm.asks(d) && swarm.asks(b));
    assert!(!swarm.asks(c) && !swarm.asks(a));
    assert_eq!(waits(&swarm, c), "2 of 2 at a time are running");
    assert_eq!(waits(&swarm, a), "2 of 2 at a time are running, and 1 came before it");
    assert!(swarm.admits().is_empty());
    // Asking again takes no other place, nor another slot.
    assert!(!swarm.asks(a) && !swarm.asks(c) && swarm.asks(d));

    swarm.ends(d, Outcome::Passed);
    assert_eq!(swarm.admits(), [c]);
    assert!(swarm.admits().is_empty());
    swarm.ends(b, Outcome::Failed);
    assert_eq!(swarm.admits(), [a]);
    assert_eq!(waits(&swarm, a), "");
}

#[test]
fn a_task_whose_helper_has_not_asked_holds_nothing() {
    let (mut swarm, _, [a, b, c]) = tasks(1, ["a", "b", "c"]);
    assert_eq!(waits(&swarm, a), "it asked for no page yet");
    assert!(swarm.asks(b));
    assert!(!swarm.asks(c));
    swarm.ends(b, Outcome::Passed);
    assert_eq!(swarm.admits(), [c]);
}

#[test]
fn a_free_slot_goes_to_who_waits_and_not_to_who_comes_just_then() {
    let (mut swarm, _, [a, b, c]) = tasks(1, ["a", "b", "c"]);
    assert!(swarm.asks(a) && !swarm.asks(b));
    swarm.ends(a, Outcome::Passed);
    assert!(!swarm.asks(c), "b was there first");
    assert_eq!(swarm.admits(), [b]);
}

#[test]
fn a_helper_that_stops_waiting_keeps_its_place_and_holds_nobody_up() {
    let (mut swarm, _, [a, b, c, d]) = tasks(1, ["a", "b", "c", "d"]);
    assert!(swarm.asks(a) && !swarm.asks(b) && !swarm.asks(c) && !swarm.asks(d));
    swarm.gives_up(b);
    swarm.ends(a, Outcome::Passed);
    assert_eq!(swarm.admits(), [c]);
    // Back before the one that came after it.
    assert!(!swarm.asks(b));
    swarm.ends(c, Outcome::Passed);
    assert_eq!(swarm.admits(), [b]);
    swarm.gives_up(b);
    assert!(swarm.live(b).is_ok(), "one that goes on is not in line");
    assert!(swarm.admits().is_empty());
}

#[test]
fn runs_do_not_take_each_others_slots() {
    let (mut swarm, _, [a, b]) = tasks(1, ["a", "b"]);
    let (other, _) = swarm.starts(Plan { jobs: 1, ..Plan::default() });
    let theirs = swarm.adds(other, "a").0;
    assert!(swarm.asks(a) && !swarm.asks(b) && swarm.asks(theirs));
}

#[test]
fn a_paused_queue_begins_nothing_and_stops_nothing() {
    let (mut swarm, run, [a, b, c]) = tasks(2, ["a", "b", "c"]);
    assert!(swarm.asks(a));
    assert_eq!(swarm.pause(run, Pauser::Planner, true), Ok(true));
    assert!(!swarm.asks(b), "a slot is free, and nobody gets it");
    assert_eq!(waits(&swarm, b), "the queue is paused");
    assert!(swarm.admits().is_empty() && swarm.live(a).is_ok());
    // Who comes meanwhile, and whose slot is free meanwhile, waits too.
    assert!(!swarm.asks(c));
    assert_eq!(waits(&swarm, c), "the queue is paused, and 1 came before it");
    swarm.ends(a, Outcome::Passed);
    assert!(swarm.admits().is_empty());
    let (text, json) = swarm.sees(run, |_| None);
    assert!(text.starts_with("ok  run_1 “checkout-suite” is open, its queue paused: 1 passed, 2 waiting"), "{text}");
    assert_eq!((json["paused"].as_bool(), json["paused_by"].as_str()), (Some(true), Some("planner")));

    assert_eq!(swarm.pause(run, Pauser::Planner, true), Ok(false), "it is already");
    assert_eq!(swarm.pause(run, Pauser::Planner, false), Ok(true));
    assert_eq!(swarm.admits(), [b, c], "in the order they came");
    assert_eq!(swarm.pause(run, Pauser::Planner, false), Ok(false));
}

#[test]
fn what_the_person_paused_only_they_resume() {
    let (mut swarm, run, [a]) = tasks(1, ["a"]);
    assert_eq!(swarm.pause(run, Pauser::Person, true), Ok(true));
    assert!(!swarm.asks(a));
    assert_eq!(waits(&swarm, a), "the person paused the queue");
    let why = swarm.pause(run, Pauser::Planner, false).unwrap_err();
    assert_eq!(why, "the person paused the queue of run_1: it goes on when they resume it");
    // Nor does the planner make it a pause of its own.
    assert_eq!(swarm.pause(run, Pauser::Planner, true), Ok(false));
    assert_eq!(swarm.runs[&run].paused, Some(Pauser::Person));
    assert_eq!(swarm.pause(run, Pauser::Person, false), Ok(true));
    assert_eq!(swarm.admits(), [a]);
    // They resume what the planner paused too.
    swarm.pause(run, Pauser::Planner, true).unwrap();
    assert_eq!(swarm.pause(run, Pauser::Person, false), Ok(true));
    let now = swarm.now;
    swarm.close_run(run, now);
    assert!(swarm.pause(run, Pauser::Person, true).unwrap_err().starts_with("run closed"));
}

#[test]
fn the_time_of_a_paused_run_goes_on() {
    let (mut swarm, run, [a, b]) = tasks(1, ["a", "b"]);
    assert!(swarm.asks(a) && !swarm.asks(b));
    swarm.pause(run, Pauser::Person, true).unwrap();
    swarm.passes_time(TASK_TIME.as_secs());
    assert_eq!(swarm.overdue(swarm.now).into_iter().map(|(late, ..)| late).collect::<Vec<_>>(), [a]);
}

/// Eight tasks of a run go on, each with its page.
fn full() -> (Bench, RunId, Vec<SessionId>) {
    let mut swarm = Bench::new();
    let (run, _) = swarm.starts(Plan { jobs: MOST_AT_ONCE, ..Plan::default() });
    let on: Vec<SessionId> = (0..MOST_AT_ONCE).map(|n| swarm.adds(run, &format!("t{n}")).0).collect();
    assert!(on.iter().all(|&session| swarm.asks(session)));
    (swarm, run, on)
}

#[test]
fn no_more_than_eight_go_on_in_all_runs_together() {
    let (mut swarm, _, on) = full();
    let (other, _) = swarm.starts_in(OTHER, Plan { jobs: 2, ..Plan::default() });
    let [x, y] = ["x", "y"].map(|name| swarm.adds(other, name).0);
    assert!(!swarm.asks(x) && !swarm.asks(y));
    assert_eq!(waits(&swarm, x), "8 of 8 at a time are running in all runs of this NyX");
    assert_eq!(waits(&swarm, y), "8 of 8 at a time are running in all runs of this NyX, and 1 came before it");
    assert!(swarm.admits().is_empty() && swarm.running() == MOST_AT_ONCE);
    swarm.ends(on[3], Outcome::Failed);
    assert_eq!(swarm.admits(), [x]);
    assert_eq!(swarm.running(), MOST_AT_ONCE);
}

#[test]
fn a_run_that_has_much_going_on_does_not_keep_another_out() {
    let (mut swarm, run, on) = full();
    // It has more that waited first.
    let more = ["more", "most"].map(|name| swarm.adds(run, name).0);
    assert!(more.iter().all(|&session| !swarm.asks(session)));
    swarm.passes_time(1);
    let (other, _) = swarm.starts_in(OTHER, Plan { jobs: 2, ..Plan::default() });
    let [x, y] = ["x", "y"].map(|name| swarm.adds(other, name).0);
    assert!(!swarm.asks(x));
    swarm.passes_time(1);
    assert!(!swarm.asks(y));
    let mut went = Vec::new();
    for &session in &on[..4] {
        swarm.ends(session, Outcome::Passed);
        went.extend(swarm.admits());
    }
    assert_eq!(went, [x, y, more[0], more[1]]);
}

/// With one slot, so that one that is lost stops everything.
#[test]
fn every_way_a_task_ends_gives_its_slot_to_the_next() {
    type Ends = fn(&mut Bench, RunId, SessionId);
    let ways: [(&str, Ends); 6] = [
        ("each outcome", |swarm, _, a| assert!(swarm.ends(a, Outcome::Blocked))),
        ("its page is closed", |swarm, _, a| {
            let now = swarm.now;
            swarm.page_opened(a, 9);
            swarm.pages_gone(vec![(9, None)], now);
        }),
        ("its time is over", |swarm, _, _| {
            swarm.passes_time(TASK_TIME.as_secs());
            for (late, outcome, why) in swarm.overdue(swarm.now) {
                let now = swarm.now;
                assert!(outcome == Outcome::TimedOut && swarm.end(late, outcome, Some(why), None, now));
            }
        }),
        ("it ends twice", |swarm, _, a| assert!(swarm.ends(a, Outcome::Passed) && !swarm.ends(a, Outcome::Failed))),
        ("it is tried again", |swarm, run, a| {
            swarm.ends(a, Outcome::Failed);
            swarm.adds(run, "a");
        }),
        ("its page never came", |swarm, _, a| assert!(swarm.page(a).is_none() && swarm.ends(a, Outcome::Incomplete))),
    ];
    for (way, ends) in ways {
        let (mut swarm, run, [a, b, c]) = tasks(1, ["a", "b", "c"]);
        assert!(swarm.asks(a) && !swarm.asks(b) && !swarm.asks(c));
        ends(&mut swarm, run, a);
        assert_eq!(swarm.admits(), [b], "{way}");
        swarm.ends(b, Outcome::Cancelled);
        assert_eq!(swarm.admits(), [c], "{way}, and once more");
    }
}

#[test]
fn a_task_waits_until_all_before_it_have_passed() {
    let mut swarm = Bench::new();
    let (run, _) = swarm.starts(Plan { jobs: 3, ..Plan::default() });
    let pay = swarm.after(run, "pay", &["login", "cart"]);
    assert!(!swarm.asks(pay));
    assert_eq!(waits(&swarm, pay), "s_login has to pass first, and is not made yet");
    let login = swarm.adds(run, "login").0;
    let cart = swarm.after(run, "cart", &["login"]);
    let other = swarm.adds(run, "other").0;
    assert_eq!(waits(&swarm, pay), "s_cart has to pass first");
    assert!(swarm.asks(login) && !swarm.asks(cart));
    assert!(swarm.asks(other), "those that cannot go on do not stand in its way");

    swarm.ends(login, Outcome::Passed);
    assert_eq!(swarm.admits(), [cart]);
    swarm.ends(cart, Outcome::Passed);
    assert_eq!(swarm.admits(), [pay]);
}

#[test]
fn a_task_that_does_not_pass_blocks_those_after_it_and_those_after_them() {
    for outcome in [Outcome::Failed, Outcome::TimedOut, Outcome::Cancelled, Outcome::Incomplete, Outcome::Blocked] {
        let mut swarm = Bench::new();
        let (run, _) = swarm.starts(Plan::default());
        let login = swarm.adds(run, "login").0;
        let (cart, pay) = (swarm.after(run, "cart", &["login"]), swarm.after(run, "pay", &["cart"]));
        let other = swarm.adds(run, "other").0;
        swarm.asks(login);
        swarm.asks(pay);
        swarm.ends(login, outcome);
        let why = |session| swarm.live(session).unwrap_err().to_string();
        assert_eq!(why(cart), format!("session blocked: s_cart takes no commands, as s_login had to pass first, and ended as {}", outcome.word()));
        assert_eq!(why(pay), "session blocked: s_pay takes no commands, as s_cart had to pass first, and ended as blocked");
        assert!(swarm.live(other).is_ok());
        assert_eq!(swarm.held_up_by(run, "login"), ["cart"]);
        // One made only now is too late as well.
        let late = swarm.after(run, "late", &["login"]);
        assert!(swarm.live(late).is_err());
        assert!(swarm.admits().is_empty());
    }
}

#[test]
fn a_task_that_was_blocked_goes_on_once_both_are_tried_again() {
    let mut swarm = Bench::new();
    let (run, _) = swarm.starts(Plan::default());
    let login = swarm.adds(run, "login").0;
    swarm.after(run, "cart", &["login"]);
    swarm.asks(login);
    swarm.ends(login, Outcome::Failed);
    let login = swarm.adds(run, "login").0;
    let cart = swarm.after(run, "cart", &["login"]);
    assert!(!swarm.asks(cart), "what counts is the newer attempt");
    assert!(swarm.asks(login));
    swarm.ends(login, Outcome::Passed);
    assert_eq!(swarm.admits(), [cart]);
}

#[test]
fn tasks_that_would_wait_for_each_other_are_not_made() {
    let mut swarm = Bench::new();
    let (run, _) = swarm.starts(Plan::default());
    let after = |others: &[&str]| (WEBKIT, Scenario { after: others.iter().map(|n| n.to_string()).collect(), ..Scenario::default() });
    let circle = |said: Result<(Member, String), String>| said.unwrap_err();
    assert_eq!(circle(swarm.make(run, "a", after(&["a"]), Ok(()))), "these tasks would wait for each other for ever: s_a after s_a");
    swarm.after(run, "a", &["x", "b"]);
    swarm.after(run, "b", &["x", "c"]);
    assert_eq!(circle(swarm.make(run, "c", after(&["d", "a"]), Ok(()))), "these tasks would wait for each other for ever: s_c after s_a after s_b after s_c");
    // It was not made at all, so without the circle it can be.
    let c = swarm.after(run, "c", &["d"]);
    assert_eq!(swarm.member(c).unwrap().attempt, 1);
    // Two ways to one task are no circle.
    swarm.after(run, "e", &["a", "b", "c"]);
}

#[test]
fn a_task_after_one_that_is_never_made_is_blocked_when_the_run_ends() {
    for late in [true, false] {
        let mut swarm = Bench::new();
        let (run, _) = swarm.starts(Plan { time: Duration::from_secs(60), ..Plan::default() });
        let (pay, thanks) = (swarm.after(run, "pay", &["logn"]), swarm.after(run, "thanks", &["pay"]));
        swarm.asks(pay);
        if late {
            swarm.passes_time(60);
            assert_eq!(swarm.runs_overdue(swarm.now), [run]);
            let now = swarm.now;
            swarm.no_more_tasks(run, now);
            swarm.out_of_time(run);
            assert!(swarm.runs_overdue(swarm.now).is_empty(), "once");
            assert!(swarm.make(run, "more", (WEBKIT, Scenario::default()), Ok(())).unwrap_err().contains("the time of run_1 is over"));
        } else {
            let now = swarm.now;
            swarm.close_run(run, now);
        }
        let (_, json) = both(&swarm.results(run, swarm.now));
        let told = |n: usize| (json[n]["outcome"].as_str().unwrap(), json[n]["why"].as_str().unwrap());
        assert_eq!(told(0), ("blocked", "s_logn had to pass first, and was never made"));
        assert_eq!(told(1), ("blocked", "s_pay had to pass first, and ended as blocked"));
        assert!(swarm.live(thanks).is_err());
    }
}

#[test]
fn the_time_of_a_task_counts_from_its_slot_and_never_goes_past_its_run() {
    let mut swarm = Bench::new();
    let (run, _) = swarm.starts(Plan { jobs: 1, time: Duration::from_secs(100), ..Plan::default() });
    let timed = |swarm: &mut Bench, name: &str, seconds| {
        let scenario = Scenario { time: Some(Duration::from_secs(seconds)), ..Scenario::default() };
        swarm.make(run, name, (WEBKIT, scenario), Ok(())).unwrap().0.session
    };
    let (a, b, c) = (timed(&mut swarm, "a", 10), timed(&mut swarm, "b", 10), timed(&mut swarm, "c", 500));
    assert_eq!(swarm.time_of(c).as_secs(), 100);
    let start = swarm.now;
    assert_eq!(swarm.due(), Some(start + Duration::from_secs(100)));
    assert!(swarm.asks(a) && !swarm.asks(b));
    swarm.passes_time(9);
    assert!(swarm.overdue(swarm.now).is_empty());
    assert_eq!(swarm.due(), Some(start + Duration::from_secs(10)));
    swarm.passes_time(1);
    assert_eq!(swarm.overdue(swarm.now), [(a, Outcome::TimedOut, "its 10 s are over".to_string())]);
    swarm.ends(a, Outcome::TimedOut);
    assert_eq!(swarm.admits(), [b]);
    assert!(swarm.overdue(swarm.now).is_empty(), "b waited all that time, and has its own");
    swarm.ends(b, Outcome::Passed);

    // The run ends for those that wait as well. They did not take too long: they
    // were never tried.
    let d = timed(&mut swarm, "d", 500);
    assert!(swarm.asks(c) && !swarm.asks(d));
    swarm.passes_time(90);
    let of_run = "the 100 s of its run are over";
    assert_eq!(swarm.overdue(swarm.now), [(c, Outcome::TimedOut, of_run.to_string()), (d, Outcome::Blocked, format!("{of_run}, and its turn had not come"))]);
}
