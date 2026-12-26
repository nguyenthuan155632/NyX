//! What a run writes is what a review reads: the two are only tied by a file.

use nyx_review::swarm::Results;
use nyx_review::{Outcome as Ended, Source};
use serde_json::Value;

use super::*;

const SAMPLE: &str = include_str!("../../../crates/nyx-review/tests/swarm/first.json");

fn pairs(given: &[(&str, &str)]) -> Vec<(String, String)> {
    given.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

/// A run of three: one that passed, one that failed, was tried again on
/// another build and passed, and one that was too slow. And its handles.
fn ran(swarm: &mut Bench) -> (RunId, Vec<String>) {
    let plan = Plan { suite: Some("shop-demo".into()), seed: Some(47), build: Some("shop-1".into()), ..Plan::default() };
    let (run, handle) = swarm.starts(plan);
    let mut handles = vec![handle];
    let mut goes = |swarm: &mut Bench, name: &str, build: Option<&str>, actual: Option<&str>| {
        let scenario = Scenario { data: pairs(&[("user", "grace"), ("access-code", "grace-code")]), asserts: pairs(&[("single-order", "Two clicks make one order")]), build: build.map(Into::into), ..Scenario::default() };
        let (member, handle) = swarm.make(run, name, (WEBKIT, scenario), Ok(())).unwrap();
        let session = member.session;
        swarm.asks(session);
        swarm.passes_time(1);
        for report in [Report::Build(build.unwrap_or("shop-1").into()), Report::Step("Signed in with grace-code".into()), Report::Text(format!("ran nyx web --session {handle} read"))] {
            swarm.takes(session, &report, None).unwrap();
        }
        handles.push(handle);
        let ended = match actual {
            Some(actual) => {
                let holds = Some(actual == "order_count = 1");
                swarm.takes(session, &Report::Assert { id: "single-order".into(), expected: "order_count = 1".into(), actual: actual.into(), holds }, Some((1280, 760))).unwrap();
                swarm.outcome(session, None).unwrap()
            }
            None => (Outcome::TimedOut, Some("its 1 s are over".into())),
        };
        let now = swarm.now;
        swarm.end(session, ended.0, ended.1, None, now);
    };
    goes(swarm, "login", None, Some("order_count = 1"));
    goes(swarm, "checkout", None, Some("order_count = 2"));
    goes(swarm, "search", None, None);
    goes(swarm, "checkout", Some("shop-2"), Some("order_count = 1"));
    (run, handles)
}

#[test]
fn a_review_reads_what_a_run_wrote_and_gets_no_secret_with_it() {
    let mut swarm = Bench::new();
    let (run, handles) = ran(&mut swarm);
    swarm.adds(run, "late");
    let now = swarm.now;
    let mut results = Results::parse(swarm.results(run, now).print(true).as_bytes()).unwrap();
    let ended: Vec<_> = results.attempts.iter().map(|a| (a.task.as_str(), a.attempt, a.outcome, a.tested())).collect();
    let want = [("login", 1, Ended::Passed, Some("shop-1")), ("checkout", 1, Ended::Failed, Some("shop-1")), ("search", 1, Ended::TimedOut, Some("shop-1")), ("checkout", 2, Ended::Passed, Some("shop-2"))];
    assert!(ended.len() == 4 && want.iter().all(|w| ended.contains(w)), "{ended:?}");
    assert_eq!((results.going, results.of().0), (1, Some("shop-demo")));
    assert_eq!(results.attempts.iter().find(|a| a.task == "search").unwrap().missing, ["single-order"]);
    let text = serde_json::to_string(&results.attempts).unwrap();
    let findings = results.findings();
    assert_eq!(findings.iter().map(|f| f.id.as_str()).collect::<Vec<_>>(), ["checkout.single-order"], "too slow is no finding");
    assert_eq!((findings[0].actual.as_deref(), findings[0].reproduce.last().map(String::as_str)), (Some("order_count = 2"), Some("Signed in with •••")));
    let text = text + &serde_json::to_string(&findings).unwrap();
    let secrets = handles.iter().map(|h| h.rsplit_once('-').unwrap().1).chain(["grace-code"]);
    for secret in secrets {
        assert!(!text.contains(secret), "{text}");
    }
}

/// A run goes on after the Mac slept, and after a later one began: its last attempt is
/// the last.
#[test]
fn a_review_has_the_attempts_in_the_order_they_ran_also_when_the_mac_slept() {
    let mut swarm = Bench::new();
    let plan = || Plan { suite: Some("shop-demo".into()), ..Plan::default() };
    let tries = |swarm: &mut Bench, run| {
        let session = swarm.adds(run, "checkout").0;
        swarm.asks(session);
        swarm.passes_time(5);
        swarm.ends(session, Outcome::Failed);
    };
    let (old, _) = swarm.starts(plan());
    tries(&mut swarm, old);
    swarm.sleeps(3600);
    let (new, _) = swarm.starts(plan());
    tries(&mut swarm, new);
    tries(&mut swarm, old);
    let mut all: Vec<_> = [new, old].into_iter().flat_map(|run| Results::parse(swarm.results(run, swarm.now).print(true).as_bytes()).unwrap().attempts).collect();
    all.sort_by(|a, b| a.order().cmp(&b.order()));
    let ran: Vec<_> = all.iter().map(|a| (a.run.split_once('.').unwrap().0, a.attempt)).collect();
    assert_eq!(ran, [("run_1", 1), ("run_2", 1), ("run_1", 2)]);
}

/// The files that the tests of the review read are of the form that a run has now.
#[test]
fn the_sample_of_the_review_has_the_fields_of_a_run() {
    let mut swarm = Bench::new();
    let (run, _) = ran(&mut swarm);
    let real: Vec<Value> = serde_json::from_str(&swarm.results(run, swarm.now).print(true)).unwrap();
    let sample: Vec<Value> = serde_json::from_str(SAMPLE).unwrap();
    let names = |of: &Value| of.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert!(sample.iter().all(|a| names(a) == names(&real[0])), "{:?}\n{:?}", names(&sample[0]), names(&real[0]));
    assert_eq!(names(&sample[2]["assertions"][0]), names(&real[1]["assertions"][0]));
    assert_eq!(names(&sample[2]["evidence"][0]), names(&real[1]["evidence"][0]));
}
