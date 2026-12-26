//! What a run of browser tests found, taken to a review, repaired and seen to
//! be gone: `nyx review import --from swarm` and what comes after it, with the
//! files of a run in place of one. No browser takes part, as none does when
//! the run was days ago.

use super::*;

/// As `nyx web swarm results RUN --json` writes them: four scenarios, and the
/// same once checkout was tried again.
const FIRST: &str = include_str!("../../crates/nyx-review/tests/swarm/first.json");
const SECOND: &str = include_str!("../../crates/nyx-review/tests/swarm/second.json");
/// The shop they were run on.
const SHOP: &str = include_str!("../../tools/swarmshop/server.py");
const HANDLER: &str = "$('place').onclick = async () => {\n";
const ID: &str = "checkout.single-order";

/// A checkout of the shop.
fn world(name: &str) -> World {
    let w = World::new(name);
    std::fs::create_dir_all(w.work().join("shop")).unwrap();
    w.commit("shop/server.py", SHOP);
    w
}

/// Its answer, and what it said beside that.
fn told(w: &World, args: &[&str], input: &str) -> (String, String) {
    let out = w.run(args, input);
    assert_eq!(out.status.code(), Some(0), "{args:?}: {}", err(&out));
    (String::from_utf8_lossy(&out.stdout).trim_end().into(), err(&out))
}

fn import(w: &World, results: &str) -> (String, String) {
    told(w, &["import", "--from", "swarm", "-"], results)
}

fn report(w: &World, review: &str) -> Value {
    serde_json::from_str(&w.says(&["report", review, "--json"], "")).unwrap()
}

/// scenarios, attempts, passed, failed, incomplete
fn counts(report: &Value) -> [u64; 5] {
    let n = |of: &str, what: &str| report[of][what].as_u64().unwrap();
    [n("scenarios", "total"), n("attempts", "total"), n("scenarios", "passed"), n("scenarios", "failed"), n("scenarios", "incomplete")]
}

/// Where the handler of the button is in the shop, as `PATH:FROM-TO`.
fn handler() -> String {
    let at = SHOP[..SHOP.find(HANDLER).unwrap()].lines().count() + 1;
    format!("shop/server.py:{at}-{}", at + 6)
}

#[test]
fn a_failure_goes_from_a_run_to_a_repair_that_was_seen_to_hold() {
    let _spawning = nyx_pty::spawn_lock();
    let w = world("swarm");
    let (review, said) = import(&w, FIRST);
    assert_eq!((review.as_str(), said.as_str()), ("r_1", "nyx review: 4 attempts, 4 of them new; 1 new finding: checkout.single-order"));
    let before = report(&w, "r_1");
    assert_eq!((counts(&before), &before["findings"]["unresolved"]), ([4, 4, 2, 1, 1], &json!(1)));

    // Somebody who read the code says where it may come from.
    let place = handler();
    assert_eq!(w.says(&["locate", "r_1", ID, &place, "--cause", "nothing stops a second click"], ""), format!("updated {ID}"));
    assert_eq!(w.says(&["locate", "r_1", ID, &place, "--cause", "nothing stops a second click"], ""), format!("unchanged {ID}"));
    assert_eq!(w.states("r_1"), ["resolved"]);
    let request = w.says(&["request", "r_1"], "");
    for has in ["> POST api/orders 200\n> POST api/orders 200", &format!("`{place}`, in the file"), "$('place').onclick = async () => {", "> Suspected cause, which nobody has proved: nothing stops a second click", "nyx web swarm retry RUN --task checkout --build BUILD", "`nyx review verify r_1 checkout.single-order --build BUILD`"] {
        assert!(request.contains(has), "{has}: {request}");
    }

    // The repair, and something else beside it.
    let repaired = SHOP.replace(HANDLER, &format!("{HANDLER}  if (sent) return;\n"));
    w.commit("shop/server.py", &repaired);
    std::fs::write(w.work().join("notes.md"), "a note\n").unwrap();
    let changes = w.says(&["changes", "r_1", ID], "");
    let line = place.rsplit_once(':').unwrap().1.split_once('-').unwrap().0.parse::<u32>().unwrap() + 1;
    assert_eq!(changes.split_once('\n').unwrap().1, format!("lines\tshop/server.py:{line}\t+1 -0\nelsewhere\tnotes.md\t+1 -0"));

    // That is committed, and nothing was tried: a commit is no proof.
    let unproven = w.run(&["verify", "r_1", ID, "--build", "shop-2"], "");
    let why = "nyx review: checkout.single-order is not checked by this: checkout was not tried again since attempt 1 at checkout in run_1.3f9ab2c4d5e6";
    assert_eq!(refused(&unproven), (4, why.into()));

    let (review, said) = import(&w, SECOND);
    assert_eq!((review.as_str(), said.as_str()), ("r_1", "nyx review: 5 attempts, 1 of them new; 0 new findings"));
    assert_eq!(w.says(&["verify", "r_1", ID, "--build", "shop-2"], ""), format!("{ID} is open, verified"));
    w.says(&["status", "r_1", ID, "resolved", "--note", "a second click is refused"], "");
    let after = report(&w, "r_1");
    assert_eq!(counts(&after), [4, 5, 3, 0, 1]);
    assert_eq!((&after["findings"]["verified"], &after["findings"]["unresolved"]), (&json!(1), &json!(0)));
    assert_eq!(after["each_finding"][0]["first"], json!({"run": "run_1.3f9ab2c4d5e6", "task": "checkout", "attempt": 1}));
    assert!(w.says(&["report", "r_1"], "").ends_with("still to look at: search"));
    // What failed first is as it was.
    let review = Arc::clone(&w.reviews()[0]);
    let first = review.tried().into_iter().find(|a| a.task == "checkout").unwrap();
    assert!(review.items[0].finding.evidence.contains("found order_count = 2") && (first.attempt, first.outcome) == (1, nyx_review::Outcome::Failed));

    // In a file, and from there in a NyX that never ran it.
    let file = w.top.join("review.json");
    w.says(&["export", "r_1", file.to_str().unwrap()], "");
    assert_eq!(w.says(&["import", file.to_str().unwrap()], ""), "r_2");
    let mut again = report(&w, "r_2");
    again["review"] = json!("r_1");
    assert_eq!(again, after);
}

#[test]
fn the_same_results_twice_are_one_finding_and_another_run_of_the_suite_is_linked() {
    let _spawning = nyx_pty::spawn_lock();
    let w = world("swarm-twice");
    let file = w.top.join("results.json");
    std::fs::write(&file, FIRST).unwrap();
    let from = file.to_str().unwrap();
    assert_eq!(told(&w, &["import", "--from", "swarm", "--title", "Shop", "--json", from], "").0, "r_1");
    assert_eq!(told(&w, &["import", "--from", "swarm", "--to", "r_1", from], ""), ("r_1".into(), "nyx review: 4 attempts, 0 of them new; 0 new findings".into()));
    let seen = |review: &str| report(&w, review)["each_finding"][0]["seen_in"].as_array().unwrap().len();
    assert_eq!((w.reviews().len(), w.reviews()[0].items.len(), seen("r_1")), (1, 1, 1));

    // The next day, by another NyX, whose first run is a run_1 too.
    let next = FIRST.replace("run_1.3f9ab2c4d5e6", "run_1.77aa88bb99cc").replace("\": 17982", "\": 17983").replace("order_count = 2", "order_count = 3");
    assert_eq!(import(&w, &next), ("r_1".into(), "nyx review: 4 attempts, 4 of them new; 0 new findings".into()));
    assert_eq!((w.reviews()[0].items.len(), seen("r_1")), (1, 2));
    assert_eq!(w.reviews()[0].items[0].finding.actual.as_deref(), Some("order_count = 2"), "as it was seen first");

    // Another suite has a checkout too, and that is another.
    let other = import(&w, &FIRST.replace("shop-demo", "other-shop").replace("run_1.3f9ab2c4d5e6", "run_2.00aa88bb99cc"));
    assert_eq!((other.0.as_str(), w.reviews().len()), ("r_2", 2));
    let (status, why) = refused(&w.run(&["import", "--from", "swarm", "--to", "r_2", "-"], FIRST));
    assert!(status == 4 && why.contains("those of the suite shop-demo go into another review"), "{why}");
}

#[test]
fn a_repair_that_does_not_hold_and_one_that_was_not_served_are_told() {
    let _spawning = nyx_pty::spawn_lock();
    let w = world("swarm-not");
    let results = |change: &dyn Fn(&mut Value)| {
        let mut all: Value = serde_json::from_str(SECOND).unwrap();
        change(&mut all[3]);
        all.to_string()
    };
    let verify = |build: &str| w.run(&["verify", "r_1", ID, "--build", build], "");
    // The server had not been started again.
    import(&w, &results(&|a| a["served"] = "shop-1".into()));
    let (status, why) = refused(&verify("shop-2"));
    assert!(status == 4 && why.ends_with("was to test shop-2, and the server said that it serves shop-1"), "{why}");
    assert_eq!(counts(&report(&w, "r_1")), [4, 5, 2, 0, 2]);

    // It was, and the shop still takes the order twice, though somebody said it does not.
    w.says(&["status", "r_1", ID, "resolved"], "");
    let third = |build: &str, failed: bool| {
        results(&|a| {
            (a["attempt"], a["build"], a["served"]) = (3.into(), build.into(), build.into());
            if failed {
                (a["outcome"], a["assertions"][0]["passed"], a["assertions"][0]["actual"]) = ("failed".into(), false.into(), "order_count = 2".into());
            }
        })
    };
    let (_, said) = import(&w, &third("shop-3", true));
    assert_eq!(said, "nyx review: 5 attempts, 1 of them new; 0 new findings\nnyx review: failed again, and open again: checkout.single-order");
    let listed: Value = serde_json::from_str(&w.says(&["list", "r_1", "--json"], "")).unwrap();
    let f = &listed["findings"][0];
    assert_eq!((f["status"].as_str(), f["verification"].as_str(), listed["attempts"].as_u64()), (Some("open"), Some("failed"), Some(6)));
    assert!(f["verification_note"].as_str().unwrap().contains("on shop-3: expected order_count = 1, found order_count = 2"));
    let out = verify("shop-3");
    assert_eq!((out.status.code(), String::from_utf8_lossy(&out.stdout).trim_end()), (Some(0), "checkout.single-order is open, failed"));
    // An attempt never changes.
    let (status, why) = refused(&w.run(&["import", "--from", "swarm", "-"], &third("shop-3", false)));
    assert!(status == 4 && why.contains("already, and it was another: an attempt never changes"), "{why}");
}

/// Has `a` go on for `took` ms from `at` ms after its run began.
fn ran(a: &mut Value, at: u64, took: u64) {
    let began = a["run_began_ms"].as_u64().unwrap();
    (a["started_ms"], a["ended_ms"]) = (at.into(), (at + took).into());
    (a["started_at_ms"], a["ended_at_ms"]) = ((began + at).into(), (began + at + took).into());
}

/// `SECOND` with other attempts at checkout in the place of its second one:
/// their number, their build, and whether it holds.
fn tried(attempts: &[(u32, &str, bool)]) -> String {
    let mut all: Vec<Value> = serde_json::from_str(SECOND).unwrap();
    let one = all.remove(3);
    all.extend(attempts.iter().map(|&(n, build, holds)| {
        let mut a = one.clone();
        (a["attempt"], a["build"], a["served"]) = (n.into(), build.into(), build.into());
        ran(&mut a, 600_000 * u64::from(n), 5000);
        if !holds {
            (a["outcome"], a["assertions"][0]["passed"], a["assertions"][0]["actual"]) = ("failed".into(), false.into(), "order_count = 2".into());
        }
        a
    }));
    Value::from(all).to_string()
}

/// A repair that did not work and the one that did come in one file.
#[test]
fn several_attempts_at_once_are_taken_as_the_last_one_has_it() {
    let _spawning = nyx_pty::spawn_lock();
    let w = world("swarm-several");
    import(&w, FIRST);
    w.says(&["status", "r_1", ID, "resolved"], "");
    assert_eq!(import(&w, &tried(&[(2, "shop-2", false), (3, "shop  3 ", true)])).1, "nyx review: 6 attempts, 2 of them new; 0 new findings");
    // The name of the build as it was given, and not as it is kept.
    assert_eq!(w.says(&["verify", "r_1", ID, "--build", " shop  3"], ""), format!("{ID} is resolved, verified"));
    let (status, why) = refused(&w.run(&["verify", "r_1", ID, "--build", "shop-2"], ""));
    assert!(status == 4 && why.contains("it failed on shop-2, in attempt 2 at checkout in ") && why.ends_with("and that is older than what says that it is gone"), "{status}: {why}");
}

/// The results of another engine come late, and take the ground from a check
/// that was right before: the import says so, and what is missing.
#[test]
fn a_check_that_does_not_stand_any_more_is_told() {
    let _spawning = nyx_pty::spawn_lock();
    // It failed in there on the first build, before and after it held on the new one.
    let all = [(3, "shop-1", false), (4, "shop-2", true), (5, "shop-1", false)];
    let lapsed = format!("\nnyx review: no longer verified: {ID}: it failed in another test too (chrome, not webkit), and checkout was not tried again since attempt 3 at checkout in run_1.3f9ab2c4d5e6");
    for (name, late, stands, said) in [("swarm-lapsed", &all[..1], None, lapsed.as_str()), ("swarm-stands", &all[..], Some(true), "")] {
        let w = world(name);
        import(&w, FIRST);
        import(&w, &tried(&[(2, "shop-2", true)]));
        w.says(&["verify", "r_1", ID, "--build", "shop-2"], "");
        let mut results: Vec<Value> = serde_json::from_str(&tried(late)).unwrap();
        results.iter_mut().filter(|a| a["task"] == "checkout" && a["attempt"].as_u64() > Some(2)).for_each(|a| a["engine"] = "chrome".into());
        let told = import(&w, &Value::from(results).to_string()).1;
        assert_eq!(told.split_once("; 0 new findings").unwrap(), (format!("nyx review: {} attempts, {} of them new", 4 + late.len(), late.len()).as_str(), said));
        assert_eq!(w.reviews()[0].items[0].verification.as_ref().map(|v| v.passed), stands, "{name}");
        let state = if stands.is_some() { "verified" } else { "unresolved" };
        assert!(w.says(&["report", "r_1"], "").contains(&format!("\nfinding\t{ID}\t{state}\t")));
    }
}

/// NyX did not take the report of a failure: that is told, and neither a pass
/// nor the proof of a repair.
#[test]
fn a_failure_that_was_not_taken_is_told_and_proves_nothing() {
    let _spawning = nyx_pty::spawn_lock();
    let w = world("swarm-lost");
    let why = "single-order: a report that it failed was not taken: no more go";
    let lost = |results: &str, at: usize| {
        let mut all: Vec<Value> = serde_json::from_str(results).unwrap();
        (all[at]["outcome"], all[at]["why"], all[at]["assertions"][0]["passed"]) = ("failed".into(), why.into(), true.into());
        Value::from(all).to_string()
    };
    let told = format!("nyx review: 1 attempt failed and made no finding, as the report of what failed was not taken; look at it and try it again: checkout ({why})");
    assert_eq!(import(&w, &lost(FIRST, 2)), ("r_1".into(), format!("nyx review: 4 attempts, 4 of them new; 0 new findings\n{told}")));
    assert_eq!(import(&w, &lost(FIRST, 2)).1, "nyx review: 4 attempts, 0 of them new; 0 new findings");
    assert!(w.says(&["report", "r_1"], "").ends_with("still to look at: checkout, search"));
    w.says(&["finish", "r_1"], "");

    assert_eq!(import(&w, FIRST).0, "r_2");
    assert_eq!(import(&w, &lost(SECOND, 3)).1, format!("nyx review: 5 attempts, 1 of them new; 0 new findings\n{told}"));
    let (status, said) = refused(&w.run(&["verify", "r_2", ID, "--build", "shop-2"], ""));
    assert!(status == 4 && said.ends_with(&format!("and that proves nothing, as the attempt ended as failed: {why}")), "{status}: {said}");
}

/// It is said how a finding stands that fails again, and that is not always
/// open: what the person said stays.
#[test]
fn what_failed_again_is_said_to_be_as_it_is() {
    let _spawning = nyx_pty::spawn_lock();
    let w = world("swarm-again");
    let (id, it) = (nyx_review::ReviewId::parse("r_1").unwrap(), [FindingId::new(0, ID)]);
    let say = |status, to: Option<&str>| drop(w.service.lock().unwrap().say(&id, &it, status, to.map(Into::into)).unwrap());
    let last = |n, build| import(&w, &tried(&[(n, build, false)])).1.lines().nth(1).unwrap_or_default().to_string();
    import(&w, FIRST);
    say(Status::Resolved, None);
    assert_eq!(last(2, "shop-2"), format!("nyx review: failed again, and still said to be resolved, which only the person takes back: {ID}"));
    say(Status::Assigned, Some("Kim"));
    w.says(&["status", "r_1", ID, "resolved"], "");
    assert_eq!(last(3, "shop-3"), format!("nyx review: failed again, and assigned, as before: {ID}"));
    say(Status::Open, None);
    w.says(&["status", "r_1", ID, "resolved"], "");
    assert_eq!(last(4, "shop-4"), format!("nyx review: failed again, and open again: {ID}"));
}

#[test]
fn a_cause_that_is_a_part_of_another_is_one_of_its_own() {
    let _spawning = nyx_pty::spawn_lock();
    let w = world("swarm-cause");
    import(&w, FIRST);
    let locate = |cause: &str| w.says(&["locate", "r_1", ID, &handler(), "--cause", cause], "");
    for (cause, word) in [("nothing stops a second click", "updated"), ("nothing stops a second", "updated"), ("nothing stops a second click", "unchanged"), ("nothing stops a second", "unchanged")] {
        assert_eq!(locate(cause), format!("{word} {ID}"), "{cause}");
    }
    let said = w.reviews()[0].items[0].finding.suggestion.clone().unwrap();
    assert_eq!(said, "Suspected cause, which nobody has proved: nothing stops a second click\n\nSuspected cause, which nobody has proved: nothing stops a second");
}

#[test]
fn nobody_points_at_lines_that_are_not_those_of_the_review() {
    let _spawning = nyx_pty::spawn_lock();
    let w = world("swarm-place");
    import(&w, FIRST);
    let locate = |at: &str| refused(&w.run(&["locate", "r_1", ID, at], ""));
    assert_eq!(locate("shop/none.py:1").0, 2);
    assert!(locate("shop/server.py:9000").1.contains("is no place to point at: it has only"));
    assert!(locate("../server.py:1").1.contains("may not have a"));
    w.commit("shop/server.py", "another\n");
    let (status, why) = locate("shop/server.py:1");
    assert!(status == 2 && why.contains("r_1 began at") && why.contains("its lines may be others"), "{why}");
    assert!(w.reviews()[0].items[0].finding.locations.is_empty());
}

#[test]
fn what_is_no_result_starts_no_review() {
    let _spawning = nyx_pty::spawn_lock();
    let w = world("swarm-bad");
    for (results, why) in [("{}", "these are no results"), ("[]", "there is no attempt in it"), (&FIRST.replace("\"run_id\"", "\"run_ix\""), "it has no run_id")] {
        let (status, said) = refused(&w.run(&["import", "--from", "swarm", "-"], results));
        assert!(status == 2 && said.contains(why), "{said}");
    }
    assert!(w.reviews().is_empty());
    // One that still goes on is no failure and no pass.
    let mut going: Value = serde_json::from_str(FIRST).unwrap();
    (going[2]["outcome"], going[2]["ended_ms"]) = ("running".into(), Value::Null);
    let (_, said) = import(&w, &going.to_string());
    assert_eq!(said, "nyx review: 3 attempts, 3 of them new; 0 new findings\nnyx review: 1 attempt not over yet and left out: import the results again once the run is done");
    assert_eq!(import(&w, FIRST).1, "nyx review: 4 attempts, 1 of them new; 1 new finding: checkout.single-order");
}

#[test]
fn how_much_sooner_a_run_was_is_told_by_one_that_did_the_same_in_turn() {
    let _spawning = nyx_pty::spawn_lock();
    let w = world("swarm-fast");
    import(&w, FIRST);
    let mut turn: Value = serde_json::from_str(&FIRST.replace("run_1.3f9ab2c4d5e6", "run_2.77aa88bb99cc")).unwrap();
    for (i, a) in turn.as_array_mut().unwrap().iter_mut().enumerate() {
        ran(a, i as u64 * 13_000, 13_000);
    }
    let file = w.top.join("turn.json");
    std::fs::write(&file, turn.to_string()).unwrap();
    let told = |file: &Path| -> Value { serde_json::from_str(&w.says(&["report", "r_1", "--json", "--baseline", file.to_str().unwrap()], "")).unwrap() };
    let speedup = &told(&file)["speedup"];
    assert_eq!((&speedup["times"], &speedup["run_ms"], &speedup["baseline_ms"]), (&json!(4.0), &json!(13_000), &json!(52_000)));
    std::fs::write(&file, FIRST.replace("run_1.3f9ab2c4d5e6", "run_2.77aa88bb99cc")).unwrap();
    let report = told(&file);
    assert!(report["speedup"].is_null() && report["speedup_why"].as_str().unwrap().contains("several tests went on at once"), "{report}");
}
