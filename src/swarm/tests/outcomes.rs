//! What becomes of an attempt. What is missing is never taken for good, and
//! what is over stays as it is.

use super::super::handle::MAX_NAME;
use super::super::record::MOST_EVIDENCE;
use super::super::scenario::{MOST_AFTER, MOST_ASSERTS};
use super::*;
use crate::browsing::{Cut, Sent};

/// A run with one task that has its page and is to report `ids`.
fn task(ids: &[&str]) -> (Bench, RunId, SessionId) {
    let mut swarm = Bench::new();
    let (run, _) = swarm.starts(Plan::default());
    let asserts = ids.iter().map(|id| (id.to_string(), format!("what {id} means"))).collect();
    let data = vec![("user".into(), "ada".into()), ("password".into(), "hunter2".into())];
    let scenario = Scenario { asserts, data, ..Scenario::default() };
    let session = swarm.make(run, "checkout", (WEBKIT, scenario), Ok(())).unwrap().0.session;
    assert!(swarm.asks(session));
    swarm.page_opened(session, 9);
    (swarm, run, session)
}

fn found(id: &str, expected: &str, actual: &str) -> Report {
    Report::Assert { id: id.into(), expected: expected.into(), actual: actual.into(), holds: (expected != actual).then_some(false) }
}

impl Bench {
    fn takes_it(&mut self, session: SessionId, report: Report) -> String {
        self.swarm.takes(session, &report, Some((1280, 760))).map_or_else(|why| format!("error  {why}"), |reply| reply.print(false))
    }

    /// As `report finish` does it.
    fn finishes(&mut self, session: SessionId, blocked: Option<&str>) -> (Outcome, String) {
        let (outcome, why) = self.swarm.outcome(session, blocked.map(String::from)).unwrap();
        assert!(self.swarm.end(session, outcome, why.clone(), None, self.now));
        (outcome, why.unwrap_or_default())
    }

    fn told(&self, run: RunId) -> serde_json::Value {
        both(&self.swarm.results(run, self.now)).1
    }
}

#[test]
fn only_a_task_that_reported_all_it_was_to_and_nothing_wrong_has_passed() {
    let (mut swarm, _, session) = task(&["order", "total"]);
    assert_eq!(swarm.takes_it(session, found("order", "1", "1")), "ok  order passed\nnote  still to report: total");
    let said = swarm.takes_it(session, found("total", "12 €", "12 €"));
    assert!(said.starts_with("ok  total passed\nnote  nothing else is to be reported"), "{said}");
    assert_eq!(swarm.finishes(session, None), (Outcome::Passed, String::new()));
}

#[test]
fn what_is_missing_is_never_a_pass() {
    // Nothing was to be reported, and nothing was.
    let (mut swarm, _, session) = task(&[]);
    assert_eq!(swarm.finishes(session, None), (Outcome::Incomplete, "no assertion was reported".into()));
    // One is left out, also when another one was reported in its place.
    let (mut swarm, _, session) = task(&["order", "total"]);
    swarm.takes_it(session, found("order", "1", "1"));
    let said = swarm.takes_it(session, found("sum", "12", "12"));
    assert!(said.contains("the task did not ask for an assertion of that name"), "{said}");
    assert_eq!(swarm.finishes(session, None), (Outcome::Incomplete, "not reported: total".into()));
    // Steps and evidence say nothing of the outcome.
    let (mut swarm, _, session) = task(&["order"]);
    swarm.takes_it(session, Report::Step("Placed the order".into()));
    swarm.takes_it(session, Report::Text("order_count = 1".into()));
    assert_eq!(swarm.finishes(session, None).0, Outcome::Incomplete);
    // It closes, or never had a page.
    let (mut swarm, _, session) = task(&["order"]);
    swarm.takes_it(session, found("order", "1", "1"));
    assert_eq!(swarm.closed_early(session).0, Outcome::Incomplete);
    let (run, _) = swarm.starts(Plan::default());
    let unseen = swarm.adds(run, "unseen").0;
    swarm.takes_it(unseen, found("order", "1", "1"));
    assert_eq!(swarm.finishes(unseen, None), (Outcome::Incomplete, "it opened no page, so what it reported is not of one".into()));
}

#[test]
fn one_assertion_that_fails_is_enough_and_is_not_taken_back() {
    let (mut swarm, run, session) = task(&["order", "total"]);
    swarm.takes_it(session, found("total", "12", "12"));
    let said = swarm.takes_it(session, found("order", "One order", "Two orders"));
    assert!(said.starts_with("ok  order failed"), "{said}");
    swarm.takes_it(session, found("order", "One order", "One order"));
    // Nor by saying that it could not go on, or by closing.
    assert_eq!(swarm.closed_early(session).0, Outcome::Failed);
    let why = "order: expected One order, found Two orders";
    assert_eq!(swarm.finishes(session, Some("the shop is down")), (Outcome::Failed, why.into()));
    let told = &swarm.told(run)[0];
    assert_eq!((told["assertion_id"].as_str(), told["actual"].as_str(), told["why"].as_str()), (Some("order"), Some("Two orders"), Some(why)));
    assert_eq!(told["assertions"].as_array().unwrap().len(), 3, "each stays as it was reported");
}

#[test]
fn two_wordings_are_no_failure_before_the_helper_says_so() {
    let unsure = |expected: &str, actual: &str| Report::Assert { id: "account".into(), expected: expected.into(), actual: actual.into(), holds: None };
    let (mut swarm, _, session) = task(&["account"]);
    let said = swarm.takes_it(session, unsure("The page names ada", "Account of ada"));
    assert!(said.starts_with("error  the two texts differ, and nothing was noted"), "{said}");
    assert!(said.contains("--pass") && said.contains("--fail"), "{said}");
    // Nothing of it counts, for or against.
    assert_eq!(swarm.outcome(session, None).unwrap().0, Outcome::Incomplete);
    assert!(swarm.takes_it(session, unsure("Account of ada", "Account of ada")).starts_with("ok  account passed"));
    assert_eq!(swarm.finishes(session, None).0, Outcome::Passed);
}

#[test]
fn a_helper_can_say_itself_whether_an_assertion_holds() {
    let holds = |holds, expected: &str, actual: &str| Report::Assert { id: "order".into(), expected: expected.into(), actual: actual.into(), holds: Some(holds) };
    let (mut swarm, _, session) = task(&["order"]);
    assert!(swarm.takes_it(session, holds(true, "a number of orders", "3")).starts_with("ok  order passed"));
    assert_eq!(swarm.finishes(session, None).0, Outcome::Passed);
    let (mut swarm, _, session) = task(&["order"]);
    assert!(swarm.takes_it(session, holds(false, "1", "1")).starts_with("ok  order failed"));
    assert_eq!(swarm.finishes(session, None).0, Outcome::Failed);
}

#[test]
fn a_task_that_cannot_go_on_is_blocked_and_says_why() {
    let (mut swarm, _, session) = task(&["order"]);
    assert_eq!(swarm.finishes(session, Some("the shop is down")), (Outcome::Blocked, "the shop is down".into()));
}

#[test]
fn what_comes_twice_or_too_late_changes_nothing_and_is_told_so() {
    let (mut swarm, run, session) = task(&["order"]);
    let step = || Report::Step("Add an item".into());
    assert_eq!(swarm.takes_it(session, step()), "ok  noted for s_checkout");
    let twice = "unchanged  this was reported before, and counts once";
    assert_eq!(swarm.takes_it(session, step()), twice);
    swarm.takes_it(session, found("order", "1", "1"));
    assert_eq!(swarm.takes_it(session, found("order", "1", "1")), twice);
    assert_eq!(swarm.takes_it(session, Report::Text("a".into())), "ok  noted for s_checkout");
    assert_eq!(swarm.takes_it(session, Report::Text("a".into())), twice);
    assert!(swarm.too_late(session).is_none());
    swarm.finishes(session, None);

    let before = swarm.told(run);
    let late = "unchanged  s_checkout has ended as passed already, in attempt 1: this changed nothing";
    assert_eq!(swarm.too_late(session).unwrap().print(false), late);
    assert_eq!(swarm.takes_it(session, found("order", "1", "2")), late);
    assert!(!swarm.ends(session, Outcome::Failed));
    assert_eq!(swarm.told(run), before);

    // Of an attempt that another one came after.
    let again = swarm.adds(run, "checkout").0;
    let stale = swarm.takes_it(session, found("order", "1", "2"));
    assert!(stale.starts_with("unchanged  stale attempt: s_checkout was made again"), "{stale}");
    assert_eq!(swarm.told(run)[0], before[0]);
    assert!(swarm.told(run)[1]["assertions"].as_array().unwrap().is_empty() && swarm.live(again).is_ok());
}

#[test]
fn a_task_tried_again_starts_anew_and_the_attempt_before_stays_as_it_was() {
    let (mut swarm, run, session) = task(&["order"]);
    swarm.takes_it(session, Report::Step("Place the order".into()));
    swarm.takes_it(session, found("order", "1", "2"));
    let cut = Cut { command: "click e7 “Place order”".into(), sent: Sent::Unsure, what: "e7 may or may not have been pressed".into() };
    let now = swarm.now;
    swarm.end(session, Outcome::TimedOut, Some("its 600 s are over".into()), Some(cut), now);
    let before = swarm.told(run)[0].clone();
    assert_eq!((before["interrupted"]["sent"].as_str(), before["interrupted"]["command"].as_str()), (Some("unsure"), Some("click e7 “Place order”")));
    assert!(swarm.ended(session, 1).print(false).contains("\nnote  it was cut off at click e7 “Place order”: e7 may or may not"));

    let with = swarm.again(run, "checkout").unwrap();
    let (member, handle) = swarm.make(run, "checkout", with, Ok(())).unwrap();
    assert_eq!((member.attempt, swarm.page(member.session)), (2, None));
    let created = swarm.created(member.session, &handle).print(false);
    assert!(created.contains("\ndata  user=ada\n") && created.contains("\nassert  order  what order means\n"), "{created}");
    let told = swarm.told(run);
    assert_eq!(told[0], before);
    assert_eq!((told[1]["outcome"].as_str(), told[1]["attempt"].as_u64(), told[1]["worker"].as_str()), (Some("waiting"), Some(2), Some("w2")));
    assert!(told[1]["steps"].as_array().unwrap().is_empty() && told[1]["interrupted"].is_null());
}

#[test]
fn what_an_attempt_keeps_is_bounded_and_the_error_says_so() {
    let (mut swarm, run, session) = task(&["order"]);
    for n in 0..MOST_EVIDENCE {
        assert!(swarm.takes_it(session, Report::Text(format!("line {n}"))).starts_with("ok"));
    }
    assert_eq!(swarm.has_room(session), Err("20 pieces of evidence are kept, and no more go".into()));
    assert!(swarm.takes_it(session, Report::Text("more".into())).starts_with("error  20 pieces of evidence"));
    assert_eq!(swarm.takes_it(session, Report::Step("x".repeat(301))), "error  the step has 301 characters, and takes up to 300");
    assert_eq!(swarm.takes_it(session, Report::Step(" \n".into())), "error  the step is empty");
    for n in 0..100 {
        swarm.takes_it(session, Report::Step(format!("step {n}")));
    }
    assert!(swarm.takes_it(session, Report::Step("more".into())).starts_with("error  100 steps are kept"));
    // It still can say what it found.
    assert!(swarm.takes_it(session, found("order", "1", "1")).starts_with("ok"));

    let pay = swarm.adds(run, "pay").0;
    let picture = |swarm: &mut Bench, n: usize, bytes| swarm.pictured(pay, format!("/shots/pay-1-{n}.png").into(), bytes, None).map(|_| ());
    assert_eq!(picture(&mut swarm, 1, 15 << 20), Ok(()));
    assert!(picture(&mut swarm, 2, 6 << 20).unwrap_err().contains("take up to 20 MB"));
    assert_eq!(picture(&mut swarm, 3, 5 << 20), Ok(()));
    swarm.ends(pay, Outcome::Incomplete);
    assert!(picture(&mut swarm, 4, 1).is_err(), "it came too late");
    assert_eq!(swarm.told(run)[1]["evidence"].as_array().unwrap().len(), 2);
}

/// `report assert ID --expected … --actual …`, with `--pass` or `--fail`.
fn says(id: &str, expected: &str, actual: &str, holds: Option<bool>) -> Report {
    Report::Assert { id: id.into(), expected: expected.into(), actual: actual.into(), holds }
}

#[test]
fn a_failure_is_taken_whatever_its_texts_are() {
    let (mut swarm, run, session) = task(&["order"]);
    assert_eq!(swarm.takes_it(session, says("order", "1", " ", Some(true))), "error  what was found is empty");
    assert_eq!(swarm.takes_it(session, says("order", "", "", None)), "error  what was expected is empty");
    assert!(swarm.takes_it(session, says("order", "1 order", "", Some(false))).starts_with("ok  order failed"));
    assert!(swarm.takes_it(session, says("page", &"é".repeat(1000), &"é".repeat(1234), Some(false))).starts_with("ok  page failed"));
    assert_eq!(swarm.finishes(session, None), (Outcome::Failed, "order: expected 1 order, found (nothing)".into()));
    let told = &swarm.told(run)[0]["assertions"][1];
    assert_eq!(told["expected"].as_str().unwrap(), "é".repeat(1000), "no longer than it may be");
    assert_eq!(told["actual"].as_str().unwrap(), format!("{}… (cut, it was longer)", "é".repeat(1000)));
    // What is the same at its beginning is not the same.
    let (mut swarm, _, session) = task(&["order"]);
    let long = |end: &str| format!("{}{end}", "x".repeat(1000));
    assert!(swarm.takes_it(session, says("order", &long("a"), &long("b"), None)).starts_with("error  the two texts differ"));
    assert!(swarm.takes_it(session, says("order", &long("a"), &long("a"), None)).starts_with("ok  order passed"));
}

/// A helper may not look at the answer: what it has to say is not lost with it.
#[test]
fn a_failure_that_was_not_taken_is_no_pass() {
    // There is room for no more assertions, or no more texts.
    for full_of_text in [false, true] {
        let (mut swarm, run, session) = task(&["order"]);
        swarm.takes_it(session, found("order", "1", "1"));
        for n in 0.. {
            let text = if full_of_text { format!("{n}{}", "x".repeat(900)) } else { n.to_string() };
            // Another task fills what a run may keep.
            let of = if full_of_text { swarm.adds(run, &format!("t{n}")).0 } else { session };
            if (0..50).any(|m| swarm.takes_it(of, found(&format!("a{m}"), &text, &text)).starts_with("error")) {
                break;
            }
        }
        assert_eq!(swarm.outcome(session, None).unwrap().0, Outcome::Passed);
        let said = swarm.takes_it(session, found("total", &"x".repeat(1000), &"y".repeat(1000)));
        let why = said.strip_prefix("error  ").unwrap().to_string();
        assert!(why.starts_with(if full_of_text { "this run has kept 600 KB" } else { "64 assertions are kept" }), "{why}");
        assert_eq!(swarm.closed_early(session).0, Outcome::Failed);
        let (outcome, told) = swarm.finishes(session, None);
        assert_eq!((outcome, told.starts_with("total: a report that it failed was not taken: ")), (Outcome::Failed, true), "{told}");
        let told = &swarm.told(run)[0];
        assert!(told["assertion_id"].is_null() && told["actual"].is_null(), "one that holds is not why: {told}");
    }
}

/// `why` has room for one thing. What else went wrong is beside it.
#[test]
fn each_failure_that_was_not_taken_is_in_the_results() {
    let refuse = |swarm: &mut Bench, session, id: &str| {
        let args = ["report", "assert", id, "--expected", "hunter2 is let in", "--fail"].map(String::from);
        swarm.not_done(session, &args, "report assert needs --actual");
    };
    let lost = |of: &str| format!("{of}: a report that it failed was not taken: report assert needs --actual");
    let (mut swarm, run, session) = task(&["order", "total"]);
    swarm.takes_it(session, found("order", "1", "2"));
    assert_eq!(swarm.told(run)[0]["not_taken"], serde_json::json!([]));
    for id in ["total", "total", "Total !"] {
        refuse(&mut swarm, session, id);
    }
    swarm.finishes(session, None);
    let told = &swarm.told(run)[0];
    assert_eq!((told["why"].as_str(), told["assertion_id"].as_str()), (Some("order: expected 1, found 2"), Some("order")));
    assert_eq!(told["not_taken"], serde_json::json!([lost("total"), lost("••• is let in")]), "each once, and no secret");
    let text = swarm.results(run, swarm.now).print(false);
    assert!(text.contains(&format!("found 2  {}  {}", lost("total"), lost("••• is let in"))), "{text}");

    // Also of one that was stopped. The one that `why` tells is not told twice.
    for (outcome, times) in [(Outcome::TimedOut, 1), (Outcome::Failed, 1)] {
        let (mut swarm, run, session) = task(&["total"]);
        refuse(&mut swarm, session, "total");
        let why = if outcome == Outcome::Failed { swarm.outcome(session, None).unwrap().1 } else { Some("its 600 s are over".into()) };
        let now = swarm.now;
        swarm.end(session, outcome, why, None, now);
        assert_eq!(swarm.told(run)[0]["not_taken"], serde_json::json!([lost("total")]));
        assert_eq!(swarm.results(run, now).print(false).matches(&lost("total")).count(), times, "{outcome:?}");
    }

    let (mut swarm, run, session) = task(&["total"]);
    (0..9).for_each(|n| refuse(&mut swarm, session, &format!("a{n}")));
    let told = swarm.told(run)[0]["not_taken"].clone();
    assert_eq!((told.as_array().unwrap().len(), told[3].as_str(), told[4].as_str()), (5, Some(lost("a3").as_str()), Some("and more")));
}

#[test]
fn what_could_not_be_read_or_came_too_late_counts_as_far_as_it_is_known() {
    let refuse = |swarm: &mut Bench, session, line: &[&str]| {
        let args: Vec<String> = line.iter().map(|w| w.to_string()).collect();
        swarm.not_done(session, &args, "it was not taken");
    };
    // A failure stays one.
    let (mut swarm, _, session) = task(&["order"]);
    swarm.takes_it(session, found("order", "1", "1"));
    refuse(&mut swarm, session, &["report", "assert", "order", "--expected", "1", "--actual", "--fail"]);
    swarm.takes_it(session, found("order", "1", "1"));
    assert_eq!(swarm.finishes(session, None), (Outcome::Failed, "order: a report that it failed was not taken: it was not taken".into()));
    // Nothing is added to what is over.
    refuse(&mut swarm, session, &["report", "assert", "total", "--fail"]);
    assert_eq!(swarm.found(session).unwrap().state.why(), Some("order: a report that it failed was not taken: it was not taken"));

    // Nobody knows what it was, until it is said again.
    let (mut swarm, _, session) = task(&["order"]);
    swarm.takes_it(session, found("order", "1", "1"));
    for (id, retried) in [("order", "order"), ("One order", "one-order")] {
        refuse(&mut swarm, session, &["report", "assert", id, "--expected", "an order", "--actual", "order 7"]);
        let (outcome, why) = swarm.outcome(session, None).unwrap();
        assert_eq!((outcome, why.unwrap().ends_with(": a report was not taken that did not say whether it holds")), (Outcome::Incomplete, true));
        assert!(swarm.takes_it(session, says(retried, "an order", "order 7", Some(true))).starts_with("ok"));
        assert_eq!(swarm.outcome(session, None).unwrap().0, Outcome::Passed, "{id}");
    }
    refuse(&mut swarm, session, &["report", "assert", "order", "--expected", "1", "--actual", "1"]);
    refuse(&mut swarm, session, &["report", "step", "Look"]);
    assert_eq!(swarm.outcome(session, None).unwrap().0, Outcome::Passed);
    refuse(&mut swarm, session, &["report", "assert"]);
    assert_eq!(swarm.finishes(session, None).0, Outcome::Incomplete);
}

/// Nothing is ever reported by such an ID, so nothing would settle it.
#[test]
fn a_report_by_an_id_with_a_secret_in_it_leaves_no_question_open() {
    let (mut swarm, _, session) = task(&["order"]);
    swarm.takes_it(session, found("order", "1", "1"));
    let said = swarm.takes_it(session, says("order-hunter2", "an order", "order 7", None));
    assert!(said.starts_with("error  the ID has a secret of the task in it"), "{said}");
    assert_eq!(swarm.outcome(session, None).unwrap().0, Outcome::Passed);
    // Also when something else was wrong with it.
    swarm.not_done(session, &["report", "assert", "order-hunter2", "--expected", "1", "--now"].map(String::from), "it was not taken");
    assert_eq!(swarm.outcome(session, None).unwrap().0, Outcome::Passed);
    // One that says that it failed is a failure whatever it is called.
    swarm.takes_it(session, says("order-hunter2", "an order", "none", Some(false)));
    assert_eq!(swarm.finishes(session, None).0, Outcome::Failed);
}

/// What a client reads of one reply is bounded too: more would come cut off.
#[test]
fn the_results_of_a_run_that_kept_all_it_can_still_fit_in_a_reply() {
    let mut swarm = Bench::new();
    let (run, _) = swarm.starts(Plan { queue: MOST_QUEUE, ..Plan::default() });
    let mut full = 0;
    for n in 0..MOST_MADE {
        let name = format!("a-task-with-a-long-name-{}", n % 100);
        // Once it is full it takes no more tasks either.
        let Ok((Member { session, .. }, _)) = swarm.make(run, &name, (WEBKIT, Scenario::default()), Ok(())) else { break };
        // Line breaks and quotes take twice their room.
        for (id, text) in [("one", "\"\n".repeat(400)), ("two", "\\".repeat(900))] {
            let said = swarm.takes_it(session, found(id, &format!("{n}{text}x"), &format!("{text}{n}x")));
            full += usize::from(said.starts_with("error  this run has kept 600 KB of text"));
        }
        for m in 0..9 {
            swarm.not_done(session, &["report", "assert", &format!("a{m}"), "--fail"].map(String::from), &"\"".repeat(2000));
        }
        swarm.finishes(session, None);
    }
    assert!(full > 0, "it did not get that far");
    let size = swarm.results(run, swarm.now).print(true).len();
    assert!(size < 1024 * 1024, "{size}");
}

/// Nor is it all in what was reported: each task has names, and ends for a reason.
#[test]
fn what_stands_around_the_reports_of_a_run_fits_in_a_reply_too() {
    let long = |n: usize, what: &str| format!("{what}-{n}-{}", "x".repeat(MAX_NAME))[..MAX_NAME].to_string();
    for many_small in [false, true] {
        let mut swarm = Bench::new();
        let label = "é".repeat(80);
        let (run, _) = swarm.starts(Plan { queue: MOST_QUEUE, suite: Some(label.clone()), build: Some(label.clone()), ..Plan::default() });
        let mut made = 0;
        for n in 0..MOST_MADE {
            let asserts = (0..MOST_ASSERTS).map(|m| (long(m, "assert"), String::new())).collect();
            let after = (0..MOST_AFTER).map(|m| long(m, "after")).collect();
            let scenario = if many_small { Scenario::default() } else { Scenario { asserts, after, ..Scenario::default() } };
            let Ok((member, _)) = swarm.make(run, &long(n, "task"), (WEBKIT, scenario), Ok(())) else { break };
            made += 1;
            for m in 0..if many_small { 64 } else { 0 } {
                swarm.takes_it(member.session, found(&format!("a{m}"), "1", "1"));
            }
            for m in 0..9 {
                swarm.not_done(member.session, &["report", "assert", &format!("a{m}"), "--fail"].map(String::from), &"\"".repeat(200));
            }
            let (now, cut) = (swarm.now, Cut { command: "\"".repeat(9000), sent: Sent::Unsure, what: "\\".repeat(9000) });
            swarm.end(member.session, Outcome::Cancelled, Some("\"".repeat(2000)), Some(cut), now);
        }
        assert!(made > 30, "{made}");
        let size = swarm.results(run, swarm.now).print(true).len();
        assert!(size < 1024 * 1024, "{size}");
        // Why it ended is there all the same.
        let told = swarm.told(run);
        assert!(told.as_array().unwrap().iter().all(|t| t["why"].as_str().unwrap().len() >= 80 && t["interrupted"]["what"].as_str().unwrap().len() >= 80));
    }
}

#[test]
fn pages_of_tasks_that_went_wrong_stay_and_the_others_go() {
    let mut swarm = Bench::new();
    let (run, _) = swarm.starts(Plan { jobs: 8, ..Plan::default() });
    use Outcome::{Blocked, Cancelled, Failed, Incomplete, Passed, TimedOut};
    let add = |swarm: &mut Bench, page: u64, outcome: Option<Outcome>| {
        let session = swarm.adds(run, &format!("t{page}")).0;
        swarm.asks(session);
        swarm.page_opened(session, page);
        swarm.passes_time(1);
        outcome.map(|outcome| swarm.ends(session, outcome));
    };
    for (page, outcome) in [(1, Some(Passed)), (2, Some(Failed)), (3, Some(Blocked)), (4, Some(TimedOut)), (5, Some(Cancelled)), (6, Some(Incomplete)), (7, None)] {
        add(&mut swarm, page, outcome);
    }
    assert_eq!(swarm.ended_pages(), (vec![1, 3, 5, 6], vec![2, 4]));
    let now = swarm.now;
    swarm.pages_gone([1, 3, 5, 6].map(|page| (page, None)).into(), now);
    assert_eq!(swarm.told(run)[0]["outcome"].as_str(), Some("passed"), "its page went, and it passed all the same");
    // The oldest goes for a new one.
    for page in 8..=10 {
        add(&mut swarm, page, Some(Failed));
    }
    assert_eq!(swarm.ended_pages(), (vec![2], vec![4, 8, 9, 10]));
    swarm.close_run(run, now);
    let (mut close, stay) = swarm.ended_pages();
    close.sort();
    assert_eq!((close, stay), (vec![2, 4, 7, 8, 9, 10], vec![]));
}

/// What one is called can be what is expected of another.
#[test]
fn an_assertion_that_waits_for_its_verdict_is_settled_by_no_other() {
    let (mut swarm, _, session) = task(&["status", "caption"]);
    swarm.takes(session, &found("status", "ok", "ok"), None).unwrap();
    assert!(swarm.takes(session, &says("status", "ok", "error", None), None).is_err());
    assert_eq!(swarm.outcome(session, None).unwrap().0, Outcome::Incomplete);
    swarm.takes(session, &found("caption", "status", "status"), None).unwrap();
    assert_eq!(swarm.outcome(session, None), Some((Outcome::Incomplete, Some("status: a report was not taken that did not say whether it holds".into()))));
    swarm.takes(session, &says("status", "ok", "error", Some(true)), None).unwrap();
    assert_eq!(swarm.outcome(session, None).unwrap().0, Outcome::Passed);

    // One without a good name is known by both of its texts.
    let (mut swarm, _, session) = task(&["order", "total"]);
    let args = ["report", "assert", "Total !", "--expected", "1", "--actual", "2"].map(String::from);
    swarm.not_done(session, &args, "it was not taken");
    for id in ["order", "total"] {
        swarm.takes(session, &found(id, "1", "1"), None).unwrap();
        assert_eq!(swarm.outcome(session, None).unwrap().0, Outcome::Incomplete, "{id}");
    }
    swarm.takes(session, &says("total", "1", "2", Some(true)), None).unwrap();
    assert_eq!(swarm.outcome(session, None).unwrap().0, Outcome::Passed);
}
