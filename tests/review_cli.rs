//! `nyx review` from end to end: the real binary, run as an agent runs it in a
//! pane, over a real socket served by the app's own code (`instance`) to the
//! service the app has. Only the event loop and its windows are left out. The
//! diff is then read as the Git panel reads it. (The two files of the app bring
//! their own tests along.)

#![allow(dead_code)]

#[path = "../src/instance.rs"]
mod instance;
#[path = "../src/status.rs"]
mod status;

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::{Arc, Mutex};

use nyx_git::Repo;
use nyx_review::{Change, Place, Resolution, Reviews, Service, Side, source};
use serde_json::{Value, json};

/// A repository with a branch, and a NyX that listens beside it.
struct World {
    top: PathBuf,
    /// Every change the service told of, in order.
    changes: Arc<Mutex<Vec<Change>>>,
    service: Arc<Mutex<Service>>,
    _server: instance::Server,
    _lock: instance::Lock,
}

impl World {
    fn new(name: &str) -> World {
        // Short: the path of a socket has at most 104 bytes.
        let top = PathBuf::from(format!("/tmp/nyx-review-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("work/src")).unwrap();
        let lock = instance::lock(&top.join("state")).unwrap().unwrap();
        let (service, changes) = (Arc::new(Mutex::new(Service::default())), Arc::new(Mutex::new(Vec::new())));
        let (s, c) = (Arc::clone(&service), Arc::clone(&changes));
        // As `main` answers: a pane of another app is none of this one's.
        let server = lock
            .serve(move |request| match request {
                instance::Request::Review(m) if m.pane.pid != std::process::id() => Ok(String::new()),
                instance::Request::Review(m) => {
                    let done = s.lock().unwrap().handle(m.pane, m.request);
                    c.lock().unwrap().extend(done.change);
                    done.answer
                }
                other => Err(format!("{other:?} is no review")),
            })
            .unwrap();
        let w = World { top, changes, service, _server: server, _lock: lock };
        w.git(&["init", "--quiet"]);
        w.git(&["symbolic-ref", "HEAD", "refs/heads/main"]);
        for (key, value) in [("user.name", "Review Test"), ("user.email", "review@example.invalid"), ("commit.gpgsign", "false"), ("core.hooksPath", "/nonexistent")] {
            w.git(&["config", key, value]);
        }
        w.commit("src/checkout.ts", &lines(80, &[]));
        w.commit("src/order.ts", &lines(30, &[]));
        w.git(&["switch", "-q", "-c", "feat"]);
        w.commit("src/checkout.ts", &lines(80, &[(12, "price();"), (60, "submit();"), (61, "submit();")]));
        w
    }

    fn work(&self) -> PathBuf {
        self.top.join("work")
    }

    /// Puts a gh in the way that answers `answer` to everything, and keeps
    /// what it was asked. Nothing reaches GitHub.
    fn fake_gh(&self, answer: &str) {
        use std::os::unix::fs::PermissionsExt;
        let bin = self.top.join("bin");
        std::fs::create_dir_all(&bin).unwrap();
        std::fs::write(bin.join("answer"), answer).unwrap();
        let script = format!("#!/bin/sh\nprintf '%s ' \"$@\" >> '{0}/asked'\ncat >> '{0}/asked'\necho >> '{0}/asked'\ncat '{0}/answer'\n", bin.display());
        std::fs::write(bin.join("gh"), script).unwrap();
        std::fs::set_permissions(bin.join("gh"), std::fs::Permissions::from_mode(0o755)).unwrap();
    }

    /// Where the locations of the first finding of `review` are, as the
    /// command lists them.
    fn states(&self, review: &str) -> Vec<String> {
        let listed: Value = serde_json::from_str(&self.says(&["list", review, "--json"], "")).unwrap();
        listed["findings"][0]["locations"].as_array().unwrap().iter().map(|l| l["state"].as_str().unwrap().to_string()).collect()
    }

    /// What git has of the repository that a review must leave as it is: the
    /// index, the refs, HEAD and the files.
    fn untouched(&self) -> Vec<Vec<u8>> {
        let git = self.work().join(".git");
        let refs = Command::new("git").arg("-C").arg(self.work()).args(["for-each-ref"]).output().unwrap().stdout;
        let read = |path: PathBuf| std::fs::read(path).unwrap_or_default();
        vec![read(git.join("index")), read(git.join("HEAD")), refs, read(self.work().join("src/checkout.ts")), read(git.join("FETCH_HEAD"))]
    }

    fn git(&self, args: &[&str]) {
        let out = Command::new("git").arg("-C").arg(self.work()).args(args).env("GIT_CONFIG_GLOBAL", "/dev/null").env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
        assert!(out.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&out.stderr));
    }

    fn commit(&self, path: &str, text: &str) {
        std::fs::write(self.work().join(path), text).unwrap();
        self.git(&["add", "--all"]);
        self.git(&["commit", "--quiet", "-m", path]);
    }

    /// `nyx review <args>` in pane `pane` of app `pid`.
    fn run_in(&self, (pid, pane): (u32, u64), args: &[&str], input: &str) -> Output {
        use std::io::Write;
        let mut child = Command::new(env!("CARGO_BIN_EXE_nyx"))
            .arg("review")
            .args(args)
            .current_dir(self.work().join("src"))
            .env("NYX_PANE", format!("{pid}:{pane}"))
            .env("NYX_SOCKET", instance::socket_path(&self.top.join("state")))
            // A stand-in for gh is found before any other (`fake_gh`).
            .env("PATH", format!("{}:{}", self.top.join("bin").display(), std::env::var("PATH").unwrap_or_default()))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let _ = child.stdin.take().unwrap().write_all(input.as_bytes());
        child.wait_with_output().unwrap()
    }

    fn run(&self, args: &[&str], input: &str) -> Output {
        self.run_in((std::process::id(), 1), args, input)
    }

    /// What it printed, when it worked.
    fn says(&self, args: &[&str], input: &str) -> String {
        let out = self.run(args, input);
        assert_eq!((out.status.code(), err(&out)), (Some(0), String::new()), "{args:?}");
        String::from_utf8(out.stdout).unwrap().trim_end().to_string()
    }

    fn reviews(&self) -> Reviews {
        self.service.lock().unwrap().reviews()
    }
}

impl Drop for World {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.top);
    }
}

fn err(out: &Output) -> String {
    String::from_utf8_lossy(&out.stderr).trim_end().to_string()
}

/// The exit status and what was said about it.
fn refused(out: &Output) -> (i32, String) {
    assert!(out.stdout.is_empty(), "{}", String::from_utf8_lossy(&out.stdout));
    (out.status.code().unwrap(), err(out))
}

fn lines(n: u32, changed: &[(u32, &str)]) -> String {
    (1..=n).map(|i| changed.iter().find(|(at, _)| *at == i).map_or(format!("line {i};\n"), |(_, t)| format!("{t}\n"))).collect()
}

fn finding(id: &str, sequence: u64, locations: Value) -> Value {
    json!({
        "version": 1, "id": id, "sequence": sequence, "severity": "high", "category": "correctness", "confidence": "reproduced",
        "title": format!("Title of {id}"), "impact": "One checkout creates two orders.", "evidence": "Two POST requests.", "locations": locations,
    })
}

#[test]
fn an_agent_publishes_two_findings_and_the_second_one_leads_to_its_lines() {
    let _spawning = nyx_pty::spawn_lock();
    let w = World::new("publish");
    let started: Value = serde_json::from_str(&w.says(&["start", "--base", "main", "--title", "Checkout review", "--agent", "tester", "--json"], "")).unwrap();
    assert_eq!((&started["review"], &started["comparison"]), (&json!("r_1"), &json!({"kind": "branch", "base": "main"})));

    let first = finding("price", 1, json!([{"kind": "diff", "path": "src/checkout.ts", "side": "new", "start": 12, "end": 12}]));
    let second = finding(
        "double-submit",
        1,
        json!([{"kind": "file", "path": "src/order.ts", "start": 18, "end": 21}, {"kind": "diff", "path": "src/checkout.ts", "side": "new", "start": 60, "end": 61}]),
    );
    assert_eq!(w.says(&["add", "r_1", "--json", "-"], &first.to_string()), "added price");
    assert_eq!(w.reviews()[0].items.len(), 1, "it is there before the next one is found");
    let file = w.top.join("second.json");
    std::fs::write(&file, second.to_string()).unwrap();
    assert_eq!(w.says(&["add", "r_1", "--json", file.to_str().unwrap()], ""), "added double-submit");

    // The review is still open. What the panel does on Show: read the diff as
    // it is, and look the finding up in it.
    let review = Arc::clone(&w.reviews()[0]);
    assert_eq!((review.state, review.title.as_str(), review.agent(&review.items[1])), (nyx_review::State::Open, "Checkout review", Some("tester")));
    let checked = source::check(&Repo::open(&review.root).unwrap(), &review.comparison, &review.snapshot, None, &review.items).unwrap();
    let Resolution::Resolved(Place::Diff(place)) = &checked.places[1][review.items[1].finding.primary().unwrap()] else { panic!("{:?}", checked.places) };
    let hunk = &checked.diff.files[place.file].hunks[place.hunk];
    assert_eq!((place.hunk, place.side), (1, Side::New));
    let shown: Vec<(&str, Option<u32>)> = hunk.lines[place.lines.clone()].iter().filter(|l| place.has(l)).map(|l| (l.text.as_str(), l.new_line)).collect();
    assert_eq!(shown, [("submit();", Some(60)), ("submit();", Some(61))]);

    assert_eq!(w.says(&["finish", "r_1"], ""), "finished r_1 with 2 findings");
    let id = nyx_review::ReviewId::parse("r_1").unwrap();
    let published = |finding: &str, first| Change::Published { review: id.clone(), finding: finding.into(), first };
    assert_eq!(*w.changes.lock().unwrap(), [Change::Started(id.clone()), published("price", true), published("double-submit", false), Change::Finished(id.clone())]);
}

#[test]
fn a_message_said_twice_out_of_order_or_by_another_changes_nothing() {
    let _spawning = nyx_pty::spawn_lock();
    let w = World::new("order");
    assert_eq!(w.says(&["start"], ""), "r_1");
    let add = |sequence, title: &str| {
        let mut f = finding("a", sequence, json!([]));
        f["title"] = json!(title);
        w.run(&["add", "r_1", "--json", "-"], &f.to_string())
    };
    let said = |out: &Output| String::from_utf8_lossy(&out.stdout).trim_end().to_string();
    assert_eq!((said(&add(2, "A")), said(&add(2, "A")), said(&add(3, "B"))), ("added a".into(), "unchanged a".into(), "updated a".into()));
    assert_eq!(refused(&add(1, "A")), (4, "nyx review: a is at sequence 3 already; 1 is out of order".into()));
    assert_eq!(refused(&add(3, "C")).0, 4);
    let other = w.run_in((std::process::id(), 2), &["add", "r_1", "--json", "-"], &finding("b", 1, json!([])).to_string());
    assert_eq!(refused(&other), (4, "nyx review: r_1 was started in another pane; only that one can add to it, finish it or dismiss it".into()));
    // The pane of a NyX that is gone, and no pane at all.
    let gone = w.run_in((1, 1), &["finish", "r_1"], "");
    assert_eq!(refused(&gone), (3, "nyx review: the NyX this shell was started in is no longer running".into()));
    let outside = Command::new(env!("CARGO_BIN_EXE_nyx")).args(["review", "finish", "r_1"]).env_remove("NYX_PANE").env_remove("NYX_SOCKET").output().unwrap();
    assert_eq!(refused(&outside), (3, "nyx review: run it in a NyX pane".into()));
    w.says(&["finish", "r_1"], "");
    assert_eq!(refused(&add(4, "D")), (4, "nyx review: r_1 is finished; start another review to add to".into()));
    assert_eq!(refused(&w.run(&["list", "r_7"], "")).0, 4);
    let titles: Vec<String> = w.reviews()[0].items.iter().map(|i| i.finding.title.clone()).collect();
    assert_eq!(titles, ["B"]);
}

#[test]
fn a_document_that_is_not_valid_never_reaches_nyx() {
    let _spawning = nyx_pty::spawn_lock();
    let w = World::new("invalid");
    w.says(&["start"], "");
    let at = |path: &str, start: u32, end: u32| json!([{"kind": "file", "path": path, "start": start, "end": end}]);
    let mut version = finding("a", 1, json!([]));
    version["version"] = json!(2);
    for (document, want) in [
        (finding("a", 1, at("/etc/passwd", 1, 1)).to_string(), "is absolute"),
        (finding("a", 1, at("../a.ts", 1, 1)).to_string(), "\"..\""),
        (finding("a", 1, at("src/order.ts", 5, 4)).to_string(), "ends at line 4, before it starts at 5"),
        (finding("a", 1, at("src/order.ts", 0, 4)).to_string(), "lines count from 1"),
        (version.to_string(), "has version 2; this NyX reads version 1"),
        (" ".repeat(40_000), "standard input has more than the 32768 bytes that are taken"),
        ("{".into(), "the finding is not valid"),
    ] {
        let (status, why) = refused(&w.run(&["add", "r_1", "--json", "-"], &document));
        assert_eq!(status, 2, "{why}");
        assert!(why.contains(want), "{why}");
    }
    assert_eq!(refused(&w.run(&["publish"], "")).0, 2);
    assert_eq!(refused(&w.run(&["start", "--base", "nowhere"], "")).0, 1, "git knows no such revision");
    assert_eq!(refused(&w.run(&["add", "r_1", "--json", "/nonexistent.json"], "")).0, 1);
    assert!(w.reviews()[0].items.is_empty());
}

#[test]
fn a_changed_branch_leaves_a_finding_stale_and_a_review_survives_a_file() {
    let _spawning = nyx_pty::spawn_lock();
    let w = World::new("stale");
    w.says(&["start", "--base=main"], "");
    let gone = json!([
        {"kind": "diff", "path": "src/checkout.ts", "side": "new", "start": 60, "end": 61},
        {"kind": "diff", "path": "src/checkout.ts", "side": "old", "start": 12, "end": 12},
        {"kind": "file", "path": "src/order.ts", "start": 90, "end": 91},
    ]);
    let out = w.run(&["add", "r_1", "--json", "-"], &finding("a", 1, gone).to_string());
    assert_eq!((out.status.code(), err(&out).as_str()), (Some(0), "nyx review: warning: src/order.ts:90-91 is unavailable: it has only 30 lines"));
    let states = |review: &str| {
        let listed: Value = serde_json::from_str(&w.says(&["list", review, "--json"], "")).unwrap();
        let places = listed["findings"][0]["locations"].as_array().unwrap().iter().map(|l| l["state"].as_str().unwrap().to_string()).collect::<Vec<_>>();
        (listed["state"].as_str().unwrap().to_string(), places)
    };
    assert_eq!(states("r_1"), ("open".into(), vec!["resolved".into(), "resolved".into(), "unavailable".into()]));
    w.says(&["finish", "r_1"], "");

    // Exported and imported by another pane, it is the same review.
    let file = w.top.join("review.json");
    assert_eq!(w.says(&["export", "r_1", file.to_str().unwrap()], ""), "");
    assert_eq!(refused(&w.run(&["export", "r_1", file.to_str().unwrap()], "")).0, 1, "never over a file");
    let imported = w.run_in((std::process::id(), 5), &["import", file.to_str().unwrap()], "");
    assert_eq!((String::from_utf8_lossy(&imported.stdout).trim_end(), err(&imported)), ("r_2", String::new()));
    let reviews = w.reviews();
    assert_eq!((&reviews[1].items, &reviews[1].snapshot, reviews[1].state), (&reviews[0].items, &reviews[0].snapshot, nyx_review::State::Finished));
    assert_eq!(w.says(&["export", "r_2"], ""), w.says(&["export", "r_1", "-"], ""));

    // Two lines more above it: its numbers are other lines now.
    let text = std::fs::read_to_string(w.work().join("src/checkout.ts")).unwrap();
    w.commit("src/checkout.ts", &format!("first();\nsecond();\n{text}"));
    assert_eq!(states("r_2").1, ["stale", "resolved", "unavailable"]);
    let text = w.says(&["list", "r_1"], "");
    let want = "r_1\tReview of feat against main\tfinished\tfeat against main\t1\na\thigh\tstale\tsrc/checkout.ts:60-61\tTitle of a";
    assert_eq!(text, want);
    assert!(Path::new(&reviews[0].root).ends_with("work"));
}

fn diff_at(path: &str, side: &str, start: u32, end: u32) -> Value {
    json!({"kind": "diff", "path": path, "side": side, "start": start, "end": end})
}

#[test]
fn what_is_staged_and_one_commit_are_each_reviewed_alone() {
    let _spawning = nyx_pty::spawn_lock();
    let w = World::new("compare");
    // Line 12 staged, line 40 not.
    std::fs::write(w.work().join("src/checkout.ts"), lines(80, &[(12, "staged();"), (60, "submit();"), (61, "submit();")])).unwrap();
    w.git(&["add", "--all"]);
    std::fs::write(w.work().join("src/checkout.ts"), lines(80, &[(12, "staged();"), (40, "later();"), (60, "submit();"), (61, "submit();")])).unwrap();
    let before = w.untouched();
    let started: Value = serde_json::from_str(&w.says(&["start", "--staged", "--json"], "")).unwrap();
    assert_eq!((&started["comparison"], &started["title"]), (&json!({"kind": "staged"}), &json!("Review of staged changes")));
    let here = finding("a", 1, json!([diff_at("src/checkout.ts", "new", 12, 12), diff_at("src/checkout.ts", "old", 12, 12), diff_at("src/checkout.ts", "new", 40, 40)]));
    let out = w.run(&["add", "r_1", "--json", "-"], &here.to_string());
    assert!(err(&out).contains("src/checkout.ts:40 is unavailable: the diff does not show all of these lines in one piece; it shows 9-15"), "{}", err(&out));
    assert_eq!(w.states("r_1"), ["resolved", "resolved", "unavailable"]);

    // The working tree has both.
    w.says(&["start"], "");
    assert_eq!(w.says(&["add", "r_2", "--json", "-"], &here.to_string()), "added a");
    assert_eq!(w.states("r_2"), ["resolved", "resolved", "resolved"]);

    // A commit, by any name git has for it, against its parent.
    let started: Value = serde_json::from_str(&w.says(&["start", "--commit", "HEAD", "--json"], "")).unwrap();
    assert_eq!(started["comparison"]["kind"], "commit");
    assert_eq!(started["comparison"]["commit"], started["snapshot"]["head"]);
    let twice = finding("b", 1, json!([diff_at("src/checkout.ts", "new", 60, 60), diff_at("src/checkout.ts", "old", 60, 60)]));
    assert_eq!(w.says(&["add", "r_3", "--json", "-"], &twice.to_string()), "added b");
    assert_eq!(w.untouched(), before, "a review only reads");

    w.git(&["reset", "-q", "--hard", "main"]);
    assert_eq!(w.states("r_1"), ["stale", "stale", "unavailable"]);
    assert_eq!(w.states("r_3"), ["resolved", "resolved"], "a commit is what it is, wherever HEAD goes");
    assert_eq!(refused(&w.run(&["start", "--commit", "nowhere"], "")).0, 1);
    assert_eq!(refused(&w.run(&["start", "--staged", "--pr", "4"], "")).0, 2);
}

#[test]
fn a_pull_request_is_reviewed_here_and_nothing_is_sent_to_github() {
    let _spawning = nyx_pty::spawn_lock();
    let w = World::new("pull");
    w.git(&["remote", "add", "origin", "https://github.com/acme/shop.git"]);
    let sha = |rev: &str| Repo::open(w.work()).unwrap().resolve(rev).unwrap();
    let answer = |head: &str| json!({"data": {"repository": {"pullRequest": {"baseRefName": "main", "baseRefOid": sha("main"), "headRefName": "feat", "headRefOid": head}}}}).to_string();
    w.fake_gh(&answer(&sha("feat")));
    // Whatever is checked out.
    w.git(&["switch", "-q", "main"]);
    let before = w.untouched();
    let started: Value = serde_json::from_str(&w.says(&["start", "--pr", "418", "--json"], "")).unwrap();
    assert_eq!((&started["comparison"], &started["title"]), (&json!({"kind": "pull-request", "number": 418}), &json!("Review of #418")));
    assert_eq!((&started["snapshot"]["branch"], &started["snapshot"]["head"]), (&json!("feat"), &json!(sha("feat"))));
    let at = json!([diff_at("src/checkout.ts", "new", 60, 61), diff_at("src/checkout.ts", "old", 12, 12)]);
    assert_eq!(w.says(&["add", "r_1", "--json", "-"], &finding("a", 1, at).to_string()), "added a");
    assert_eq!(w.states("r_1"), ["resolved", "resolved"]);
    assert_eq!(w.untouched(), before);

    // Pushed to since: until that is fetched nobody knows, and it says so.
    w.fake_gh(&answer(&"a".repeat(40)));
    let out = w.run(&["list", "r_1", "--json"], "");
    assert!(err(&out).contains("commit aaaaaaa of #418 is not in this repository; get it first, as with git fetch origin pull/418/head"), "{}", err(&out));
    let listed: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(listed["findings"][0]["locations"][0]["state"], "unavailable");
    assert_eq!(refused(&w.run(&["start", "--pr", "418"], "")).0, 1);
    w.git(&["switch", "-q", "feat"]);
    w.commit("src/checkout.ts", &format!("first();\n{}", lines(80, &[(12, "price();"), (60, "submit();"), (61, "submit();")])));
    w.fake_gh(&answer(&sha("feat")));
    assert_eq!(w.states("r_1"), ["stale", "resolved"]);

    // GitHub cannot be asked: it is said, and what it was is looked at.
    w.fake_gh("{\"errors\":[{\"message\":\"Something went wrong\"}]}");
    let out = w.run(&["list", "r_1", "--json"], "");
    assert!(err(&out).contains("cannot look up #418") && err(&out).contains("as it was when the review began"), "{}", err(&out));
    let (status, why) = refused(&w.run(&["start", "--pr", "418"], ""));
    assert!(status == 1 && why.contains("cannot look up #418"), "{why}");

    // Every one of those was a question: no write, and nothing but queries.
    let asked = std::fs::read_to_string(w.top.join("bin/asked")).unwrap();
    assert!(asked.lines().count() >= 6);
    for line in asked.lines() {
        assert!(line.starts_with("api graphql --hostname github.com --input - {\"query\":\"query(") && !line.contains("mutation"), "{line}");
    }
}

#[test]
fn a_renamed_file_and_a_removed_line_are_found_by_either_name() {
    let _spawning = nyx_pty::spawn_lock();
    let w = World::new("renamed");
    w.git(&["mv", "src/order.ts", "src/orders.ts"]);
    w.commit("src/orders.ts", &lines(30, &[(20, "twenty();")]).replace("line 5;\n", ""));
    w.says(&["start", "--base", "main"], "");
    let at = json!([diff_at("src/orders.ts", "old", 5, 5), diff_at("src/order.ts", "new", 19, 19), diff_at("src/order.ts", "old", 20, 20)]);
    assert_eq!(w.says(&["add", "r_1", "--json", "-"], &finding("a", 1, at).to_string()), "added a");
    let item = Arc::clone(&w.reviews()[0].items[0]);
    let texts: Vec<&str> = (0..3).map(|i| item.anchor(i).unwrap().text.as_str()).collect();
    assert_eq!(texts, ["line 5;", "twenty();", "line 20;"]);
    assert_eq!(w.states("r_1"), ["resolved"; 3]);
}

#[test]
fn a_review_is_dismissed_by_its_own_pane_and_leaves_nothing() {
    let _spawning = nyx_pty::spawn_lock();
    let w = World::new("dismiss");
    w.says(&["start"], "");
    w.says(&["add", "r_1", "--json", "-"], &finding("a", 1, json!([{"kind": "file", "path": "src/order.ts", "start": 1, "end": 2}])).to_string());
    w.says(&["finish", "r_1"], "");
    assert_eq!(refused(&w.run_in((std::process::id(), 2), &["dismiss", "r_1"], "")).0, 4);
    assert_eq!(w.says(&["dismiss", "r_1"], ""), "dismissed r_1");
    assert!(w.reviews().is_empty());
    let id = nyx_review::ReviewId::parse("r_1").unwrap();
    assert_eq!(w.changes.lock().unwrap().last(), Some(&Change::Dismissed(id)));
    assert_eq!(refused(&w.run(&["list", "r_1"], "")), (4, "nyx review: there is no review r_1; NyX keeps the last 20 until it quits".into()));
}
