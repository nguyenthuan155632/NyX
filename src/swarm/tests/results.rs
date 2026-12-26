//! What is told of a run: to who planned it, to each helper of its own task, and
//! to nobody what is a secret.

use super::*;
use crate::browsing::{Cut, Sent};

fn words(given: &[(&str, &str)]) -> Vec<(String, String)> {
    given.iter().map(|(a, b)| (a.to_string(), b.to_string())).collect()
}

/// The example of the plan for this, down to its values.
#[test]
fn a_result_has_what_the_plan_asks_for() {
    let mut swarm = Bench::new();
    let plan = Plan { suite: Some("orders-v1".into()), seed: Some(47), build: Some("fixture-v1".into()), ..Plan::default() };
    let (run, _) = swarm.starts(plan);
    swarm.adds(run, "login");
    let scenario = Scenario { asserts: words(&[("single-order", "A double click makes one order"), ("total", "")]), ..Scenario::default() };
    let session = swarm.make(run, "checkout", (WEBKIT, scenario), Ok(())).unwrap().0.session;
    swarm.passes_time(1);
    swarm.asks(session);
    swarm.passes_time(1);
    for (step, drove) in [("Add item", Drove::Looks), ("Click Place order twice before the first reply", Drove::Acts)] {
        swarm.drove(session, drove);
        swarm.takes(session, &Report::Step(step.into()), None).unwrap();
    }
    let found = |id: &str, expected: &str, actual: &str| Report::Assert { id: id.into(), expected: expected.into(), actual: actual.into(), holds: (expected != actual).then_some(false) };
    swarm.takes(session, &found("total", "12", "12"), Some((1280, 700))).unwrap();
    swarm.takes(session, &found("single-order", "One order", "Two orders"), Some((1280, 760))).unwrap();
    swarm.takes(session, &Report::Text("order_count = 2".into()), None).unwrap();
    let (outcome, why) = swarm.outcome(session, None).unwrap();
    let now = swarm.now;
    swarm.end(session, outcome, why, None, now);
    swarm.passes_time(60);

    let (text, json) = both(&swarm.results(run, swarm.now));
    let told = &json[1];
    let plans: serde_json::Value = serde_json::from_str(
        r#"{"version":1,"run":"run_1","task":"checkout","attempt":1,"worker":"w2","engine":"webkit","outcome":"failed","suite":"orders-v1","seed":47,
            "viewport":[1280,760],"assertion_id":"single-order","build":"fixture-v1","elapsed_ms":1000,
            "steps":["Add item","Click Place order twice before the first reply"],"expected":"One order","actual":"Two orders",
            "evidence":[{"kind":"text","text":"order_count = 2"}]}"#,
    )
    .unwrap();
    for (field, value) in plans.as_object().unwrap() {
        assert_eq!(&told[field], value, "{field}");
    }
    assert_eq!((told["asked_ms"].as_u64(), told["started_ms"].as_u64(), told["ended_ms"].as_u64()), (Some(1000), Some(1000), Some(2000)));
    assert_eq!((told["mode"].as_str(), told["commands"].as_u64()), (Some("direct"), Some(2)));
    let both = told["assertions"].as_array().unwrap();
    assert_eq!((both[0]["id"].as_str(), both[0]["passed"].as_bool(), both[0]["viewport"][1].as_u64()), (Some("total"), Some(true), Some(700)));
    assert_eq!((both[1]["says"].as_str(), both[1]["declared"].as_bool()), (Some("A double click makes one order"), Some(true)));
    // One that is not over is no outcome.
    assert_eq!((json[0]["outcome"].as_str(), json[0]["ended_ms"].is_null()), (Some("waiting"), true));
    assert_eq!(
        text,
        "ok  2 attempts of run_1: 1 failed, 1 not over\n\
         login  waiting  WebKit  0.0 s\n\
         checkout  failed  WebKit  1.0 s  single-order: expected One order, found Two orders"
    );
}

#[test]
fn results_are_there_after_the_run_is_closed_and_say_what_became_of_the_rest() {
    let mut swarm = Bench::new();
    let (run, handle) = swarm.starts(Plan::default());
    let (goes, waits) = (swarm.adds(run, "goes").0, swarm.adds(run, "waits").0);
    swarm.asks(goes);
    let now = swarm.now;
    swarm.close_run(run, now);
    let (_, json) = both(&swarm.results(swarm.run(&handle, TERMINAL).unwrap(), now));
    for row in json.as_array().unwrap() {
        assert_eq!((row["outcome"].as_str(), row["why"].as_str()), (Some("cancelled"), Some("its run was closed")));
    }
    assert!(json[0]["started_ms"].is_u64() && json[1]["started_ms"].is_null());
    assert!(swarm.live(waits).is_err());
}

/// A commit is not what a server serves: the run says what is to be tested, and
/// the server what it has.
#[test]
fn each_attempt_has_the_build_it_was_for_and_the_one_the_server_said() {
    let mut swarm = Bench::new();
    let (run, _) = swarm.starts(Plan { build: Some("shop-1".into()), ..Plan::default() });
    let (first, _) = swarm.adds(run, "checkout");
    let said = |build: &str| Report::Build(build.into());
    assert!(both(&swarm.takes(first, &said("shop-1"), None).unwrap()).0.starts_with("ok  noted"));
    assert!(both(&swarm.takes(first, &said(" shop-1 "), None).unwrap()).0.starts_with("unchanged"));
    let (brief, json) = both(&swarm.brief(first));
    assert!(brief.contains("\nbuild  shop-1\nhow  ") && brief.contains("report build"), "{brief}");
    assert_eq!(json["build"].as_str(), Some("shop-1"));
    swarm.ends(first, Outcome::Failed);

    let (setup, scenario) = swarm.again(run, "checkout").unwrap();
    let setup = Setup { viewport: Some((390, 844)), ..setup };
    let second = swarm.make(run, "checkout", (setup, Scenario { build: Some("shop-2".into()), ..scenario }), Ok(())).unwrap().0.session;
    for build in ["shop-1", "shop-2"] {
        swarm.takes(second, &said(build), None).unwrap();
    }
    swarm.ends(second, Outcome::Failed);
    // The third is for what the second was for.
    let again = swarm.again(run, "checkout").unwrap();
    swarm.make(run, "checkout", again, Ok(())).unwrap();
    let (_, json) = both(&swarm.results(run, swarm.now));
    let builds: Vec<_> = json.as_array().unwrap().iter().map(|a| (a["build"].as_str().unwrap(), a["served"].as_str())).collect();
    assert_eq!(builds, [("shop-1", Some("shop-1")), ("shop-2", Some("shop-1, then shop-2")), ("shop-2", None)]);
    assert_eq!((&json[0]["asked_viewport"], &json[1]["asked_viewport"]), (&serde_json::Value::Null, &serde_json::json!([390, 844])));
}

/// `run_1` is there again in the next NyX.
#[test]
fn a_run_is_known_by_more_than_its_number_and_not_by_its_handle() {
    let (mut one, mut other) = (Bench::new(), Bench::new());
    let known = |swarm: &mut Bench| {
        let (run, handle) = swarm.starts(Plan::default());
        swarm.adds(run, "login");
        let (_, json) = both(&swarm.results(run, swarm.now));
        assert_eq!(json[0]["run"].as_str(), Some("run_1"));
        assert!(json[0]["run_began_ms"].as_u64().unwrap() > 1_700_000_000_000);
        let known = json[0]["run_id"].as_str().unwrap().to_string();
        let mark = known.strip_prefix("run_1.").unwrap();
        assert!(mark.len() == 12 && !handle.contains(mark), "{known}");
        assert_eq!(swarm.run(&known, TERMINAL), Err(Refused::NoRunHandle));
        known
    };
    assert_ne!(known(&mut one), known(&mut other));
}

#[test]
fn no_result_has_a_secret_or_a_handle() {
    let mut swarm = Bench::new();
    let (run, run_handle) = swarm.starts(Plan::default());
    let data = words(&[("user", "ada"), ("password", "hunter2"), ("API-Token", "tok-55aa"), ("pin", "42"), ("shipping", "express")]);
    let scenario = Scenario { data, goal: Some("Sign in with hunter2".into()), ..Scenario::default() };
    let (member, handle) = swarm.make(run, "login", (WEBKIT, scenario), Ok(())).unwrap();
    let session = member.session;
    swarm.asks(session);
    // Its helper is told all of it.
    for reply in [swarm.created(session, &handle), swarm.brief(session)] {
        let (text, json) = both(&reply);
        assert!(text.contains("data  password=hunter2") && text.contains("goal  Sign in with hunter2"), "{text}");
        assert_eq!(json["data"]["API-Token"].as_str(), Some("tok-55aa"));
    }

    let reports = [
        Report::Step("Typed hunter2 as ada".into()),
        Report::Text(format!("ran nyx web --session {handle} read for {run_handle}\u{7}, got tok-55aa")),
        Report::Assert { id: "in".into(), expected: "hunter2 is taken".into(), actual: "hunter2 is wrong".into(), holds: Some(false) },
    ];
    for report in &reports {
        swarm.takes(session, report, None).unwrap();
    }
    let cut = Cut { command: "open http://a.test/?k=hunter2".into(), sent: Sent::Yes, what: "http://a.test/?k=hunter2 was loading".into() };
    let now = swarm.now;
    swarm.end(session, Outcome::Blocked, Some("hunter2 did not work".into()), Some(cut), now);
    let secrets = ["hunter2", "tok-55aa", handle.rsplit_once('-').unwrap().1, run_handle.rsplit_once('-').unwrap().1];
    for reply in [swarm.results(run, now), swarm.status(run, |_| None, &Default::default(), now), swarm.ended(session, 0)] {
        for json in [true, false] {
            let text = reply.print(json);
            assert!(secrets.iter().all(|s| !text.contains(s)), "{text}");
        }
    }
    let (_, json) = both(&swarm.results(run, now));
    assert_eq!(json[0]["steps"][0].as_str(), Some("Typed ••• as ada"));
    assert_eq!(json[0]["evidence"][0]["text"].as_str(), Some("ran nyx web --session s_login-••• read for run_1-•••, got •••"));
    let data = &json[0]["data"];
    assert_eq!((data["user"].as_str(), data["pin"].as_str(), data["shipping"].as_str()), (Some("ada"), Some("•••"), Some("express")));
}

#[test]
fn nothing_is_left_of_a_secret_that_has_another_in_it() {
    let mut swarm = Bench::new();
    let (run, run_handle) = swarm.starts(Plan::default());
    // One is a part of the next, one has a space too many, and one is the name of
    // the task.
    let data = words(&[("password", "hunter"), ("token", "hunter2-long"), ("pass", " swordfish "), ("secret", "login")]);
    let (member, handle) = swarm.make(run, "login", (WEBKIT, Scenario { data, ..Scenario::default() }), Ok(())).unwrap();
    let secrets = [&handle, &run_handle].map(|h| h.rsplit_once('-').unwrap().1.to_string());
    for text in ["hunter2-long, hunter", "typed swordfish", &format!("\u{1b}[0m{handle}done"), &format!("x{run_handle}y")] {
        swarm.takes(member.session, &Report::Step(text.into()), None).unwrap();
    }
    let (_, json) = both(&swarm.results(run, swarm.now));
    assert_eq!(json[0]["steps"], serde_json::json!(["•••, •••", "typed •••", "[0ms_•••-•••done", "xrun_1-•••y"]));
    assert_eq!(json[0]["data"]["pass"].as_str(), Some("•••"));
    let all = json.to_string();
    assert!(secrets.iter().all(|s| !all.contains(s)) && !all.contains("swordfish") && !all.contains("2-long"), "{all}");
    // Two secrets are not the same for both being hidden.
    let same = |expected: &str, actual: &str| Report::Assert { id: "in".into(), expected: expected.into(), actual: actual.into(), holds: None };
    assert!(swarm.takes(member.session, &same("hunter", "swordfish"), None).unwrap_err().starts_with("the two texts differ"));
}

/// It is all its helper has.
#[test]
fn a_brief_says_all_of_one_task_and_nothing_of_the_others() {
    let mut swarm = Bench::new();
    let (run, _) = swarm.starts(Plan { jobs: 1, ..Plan::default() });
    let other = Scenario { goal: Some("Something else".into()), data: words(&[("user", "grace")]), ..Scenario::default() };
    let other = swarm.make(run, "search", (WEBKIT, other), Ok(())).unwrap().0.session;
    let scenario = Scenario {
        after: vec!["search".into()],
        goal: Some("Place an order\nand look at it".into()),
        data: words(&[("user", "ada")]),
        asserts: words(&[("single-order", "One order exists"), ("total", "")]),
        time: Some(Duration::from_secs(90)),
        build: None,
    };
    let setup = Setup { viewport: Some((390, 844)), ..WEBKIT };
    let (member, handle) = swarm.make(run, "checkout", (setup, scenario), Ok(())).unwrap();
    let lines = "\n\
        goal  Place an order\n      and look at it\n\
        after  s_search\n\
        data  user=ada\n\
        assert  single-order  One order exists\n\
        assert  total\n\
        page  390 x 844 px\n\
        time  90 s from your first page";
    assert_eq!(swarm.created(member.session, &handle).print(false), format!("ok  {handle}{lines}"));
    let (text, json) = both(&swarm.brief(member.session));
    assert!(text.starts_with(&format!("ok  s_checkout of run_1, attempt 1: waiting, s_search has to pass first{lines}\nhow  ")), "{text}");
    assert!(!text.contains("grace") && !text.contains("Something else"));
    assert_eq!((json["goal"].as_str(), json["deadline"].as_u64(), json["viewport"][0].as_u64()), (Some("Place an order\nand look at it"), Some(90), Some(390)));
    assert_eq!((json["assertions"][0]["id"].as_str(), json["data"]["user"].as_str()), (Some("single-order"), Some("ada")));
    assert!(json["handle"].is_null());

    swarm.asks(other);
    swarm.ends(other, Outcome::Failed);
    assert!(swarm.brief(member.session).print(false).contains("attempt 1: blocked"));
}

#[test]
fn how_a_page_was_driven_is_told_as_it_was() {
    use Drove::{Acts, Flow, Looks};
    for (drove, mode) in [(&[][..], "direct"), (&[Looks], "direct"), (&[Looks, Acts], "direct"), (&[Looks, Flow, Flow, Looks], "flow"), (&[Flow, Acts], "mixed")] {
        let mut swarm = Bench::new();
        let (run, _) = swarm.starts(Plan::default());
        let session = swarm.adds(run, "a").0;
        drove.iter().for_each(|&what| swarm.drove(session, what));
        assert_eq!(both(&swarm.results(run, swarm.now)).1[0]["mode"].as_str(), Some(mode), "{drove:?}");
    }
}

#[test]
fn what_a_task_was_given_is_told_without_the_secrets_in_it() {
    let mut swarm = Bench::new();
    let (run, _) = swarm.starts(Plan::default());
    let scenario = Scenario {
        data: words(&[("token", "sample1234"), ("password", "a b&c?"), ("url", "http://a.test/?k=sample1234")]),
        asserts: words(&[("token", "sample1234 no longer works")]),
        goal: Some("See that sample1234 is refused".into()),
        ..Scenario::default()
    };
    let session = swarm.make(run, "rotate", (WEBKIT, scenario), Ok(())).unwrap().0.session;
    swarm.asks(session);
    swarm.page_opened(session, 9);
    // Its page has them in its address, as addresses are written.
    let urls = ["http://a.test/?k=sample1234", "http://a.test/?p=a+b%26c%3F", "http://a.test/a%20b%26c%3F", "http://a.test/#a%20b&c?"];
    for url in urls {
        let look = |_: u64| Some(Look { url: url.into(), driver: "agent", doing: format!("open {url}"), ..Look::default() });
        let status = swarm.status(run, look, &Default::default(), swarm.now);
        let list = swarm.overview(&[], look, swarm.now);
        for text in [status.print(true), status.print(false), list[0].workers[0].doing.clone()] {
            assert!(text.contains("http://a.test/") && text.contains("•••"), "{text}");
            assert!(["sample1234", "b%26c", "b&c"].iter().all(|s| !text.contains(s)), "{text}");
        }
    }
    let failed = Report::Assert { id: "token".into(), expected: "disabled".into(), actual: "valid".into(), holds: Some(false) };
    swarm.takes(session, &failed, None).unwrap();
    // Its helper needs them.
    let brief = swarm.brief(session).print(false);
    assert!(brief.contains("goal  See that sample1234") && brief.contains("assert  token  sample1234 no longer") && brief.contains("?k=sample1234"), "{brief}");
    swarm.ends(session, Outcome::Failed);
    let (text, json) = both(&swarm.results(run, swarm.now));
    assert!(!json.to_string().contains("sample1234") && !text.contains("sample1234"), "{json}");
    assert_eq!((json[0]["assertions"][0]["says"].as_str(), json[0]["data"]["url"].as_str()), (Some("••• no longer works"), Some("http://a.test/?k=•••")));
}

/// A name is what the next attempt, a review and the person know something by, so it
/// is told as it is.
#[test]
fn no_name_has_a_secret_in_it() {
    let mut swarm = Bench::new();
    let (run, handle) = swarm.starts(Plan::default());
    let data = || words(&[("token", "Sample1234"), ("password", "login")]);
    let make = |swarm: &mut Bench, run, name: &str, scenario: Scenario| swarm.make(run, name, (WEBKIT, Scenario { data: data(), ..scenario }), Ok(())).map(|(member, _)| member.session);
    let none = Scenario::default;
    for (name, scenario, what) in [
        ("no-sample1234", none(), "the name of the task"),
        (&*handle.replace("run_1", "s_a"), none(), "the name of the task"),
        ("a", Scenario { after: vec!["sample1234".into()], ..none() }, "--after"),
        ("a", Scenario { asserts: words(&[("in", ""), ("sample1234-out", "")]), ..none() }, "the ID of an assertion"),
        ("a", Scenario { build: Some("of Sample1234".into()), ..none() }, "--build"),
    ] {
        let said = make(&mut swarm, run, name, scenario).unwrap_err();
        assert!(said.starts_with(&format!("{what} has a secret of the task in it")) && !said.contains("1234"), "{said}");
    }
    let (other, _) = swarm.starts(Plan { suite: Some("sample1234".into()), ..Plan::default() });
    assert!(make(&mut swarm, other, "a", none()).unwrap_err().starts_with("--suite has"));
    // One that is a word is no secret there.
    let session = make(&mut swarm, run, "login", Scenario { asserts: words(&[("login-works", "")]), ..none() }).unwrap();
    // Nor does its helper bring one in, and what failed stays so.
    let out = Report::Assert { id: "sample1234".into(), expected: "1".into(), actual: "2".into(), holds: Some(false) };
    assert!(swarm.takes(session, &out, None).unwrap_err().starts_with("the ID has a secret of the task in it"));
    let (outcome, why) = swarm.outcome(session, None).unwrap();
    assert!(outcome == Outcome::Failed && why.unwrap().starts_with("an assertion: a report that it failed was not taken"));
    swarm.ends(session, Outcome::Failed);
    let (_, json) = both(&swarm.results(run, swarm.now));
    assert!(!json.to_string().to_lowercase().contains("sample1234") && json[0]["task"].as_str() == Some("login"), "{json}");
}
