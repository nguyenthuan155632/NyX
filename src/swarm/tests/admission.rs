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
            for (late, why) in swarm.overdue(swarm.now) {
                let now = swarm.now;
                assert!(swarm.end(late, Outcome::TimedOut, Some(why), None, now));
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
    assert_eq!(swarm.overdue(swarm.now), [(a, "its 10 s are over".to_string())]);
    swarm.ends(a, Outcome::TimedOut);
    assert_eq!(swarm.admits(), [b]);
    assert!(swarm.overdue(swarm.now).is_empty(), "b waited all that time, and has its own");
    swarm.ends(b, Outcome::Passed);

    // The run ends for those that wait as well.
    swarm.passes_time(90);
    assert_eq!(swarm.overdue(swarm.now), [(c, "the 100 s of its run are over".to_string())]);
}
