//! `nyx review` from end to end: the real binary, run as an agent runs it in a
//! pane, over a real socket served by the app's own code (`instance`) to the
//! service the app has. Only the event loop and its windows are left out. The
//! diff is then read as the Git panel reads it. (The files of the app bring
//! their own tests along.)

#![allow(dead_code)]

/// The files of the app that the socket needs. Pilot's requests come over it
/// too, and what they are made of, and which programs are agents, is all that is
/// here of Pilot.
#[path = "../src"]
mod app {
    pub mod instance;
    pub mod status;
    pub mod pilot {
        mod clean;
        pub mod kinds;
        mod unseen;
        pub mod words;
    }
}

/// Runs of browser tests, by the files they leave.
#[path = "review_cli/swarm.rs"]
mod swarm;

use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nyx_git::Repo;
use nyx_review::wire::{self, Request};
use nyx_review::{Change, Comparison, FindingId, NewReview, Origin, Pane, Place, Resolution, Reviews, Service, Side, Snapshot, Status, source};
use serde_json::{Value, json};

use app::{instance, pilot, status};

/// A repository with a branch, and a NyX that listens beside it.
struct World {
    top: PathBuf,
    /// Every change the service told of, in order.
    changes: Arc<Mutex<Vec<Change>>>,
    service: Arc<Mutex<Service>>,
    /// Refuse a finding of a file once there are so many.
    full: Arc<AtomicUsize>,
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
        let full = Arc::new(AtomicUsize::new(usize::MAX));
        let (s, c, most) = (Arc::clone(&service), Arc::clone(&changes), Arc::clone(&full));
        // As `main` answers: a pane of another app is none of this one's.
        let server = lock
            .serve(move |request| match request {
                instance::Request::Review(m) if m.pane.pid != std::process::id() => Ok(String::new()),
                // And as the app does: what waited too long is not done.
                instance::Request::Review(m) if instance::too_late(instance::asked(m.sent, Instant::now(), instance::uptime()), Instant::now()) => Err(instance::BUSY.into()),
                instance::Request::Review(m) => {
                    if matches!(&m.request, Request::Import { .. }) && s.lock().unwrap().reviews().last().is_some_and(|r| r.items.len() >= most.load(Ordering::Relaxed)) {
                        return Err("there is no more room".into());
                    }
                    let done = s.lock().unwrap().handle(m.pane, m.request);
                    c.lock().unwrap().extend(done.change);
                    done.answer
                }
                other => Err(format!("{other:?} is no review")),
            })
            .unwrap();
        let w = World { top, changes, service, full, _server: server, _lock: lock };
        w.git(&["init", "--quiet"]);
        w.git(&["symbolic-ref", "HEAD", "refs/heads/main"]);
        for (key, value) in [("user.name", "Review Test"), ("user.email", "review@example.invalid"), ("commit.gpgsign", "false"), ("core.hooksPath", "/nonexistent"), ("diff.context", "3"), ("diff.interHunkContext", "0")] {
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
            // How git is set up on this Mac is nothing to a test: with another
            // `diff.context`, a diff shows other lines.
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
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
    let published = |finding: &str, first| Change::Published { review: id.clone(), finding: FindingId::new(0, finding), first };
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
    assert_eq!(refused(&other), (4, "nyx review: r_1 was started in another pane; only that one can add to it, finish it or dismiss it, and a contributor with its token (--as)".into()));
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

/// A client that was told, or found, that NyX did not answer says so with exit
/// status 3, and an agent tries again: what it asked first must not be done
/// after all.
#[test]
fn a_message_that_waited_too_long_is_not_carried_out() {
    let _spawning = nyx_pty::spawn_lock();
    let w = World::new("late");
    let pane = Pane { pid: std::process::id(), pane: 1 };
    let new = NewReview { root: "/work".into(), title: "Late".into(), agent: None, comparison: Comparison::Working, snapshot: Snapshot::default(), origin: Origin::Agent };
    let send = |sent: Duration| instance::ask(&instance::socket_path(&w.top.join("state")), &wire::encode(pane, sent, &Request::Start { new: new.clone() }).unwrap());
    // It was in line for as long as a client waits.
    assert_eq!(send(instance::uptime() - Duration::from_secs(3)).unwrap_err().to_string(), instance::BUSY);
    assert!(w.reviews().is_empty() && w.changes.lock().unwrap().is_empty());
    assert_eq!(send(instance::uptime()).unwrap(), "{\"review\":\"r_1\"}");
    // The command says when it sent something: another that takes the messages
    // sees it.
    let lock = instance::lock(&w.top.join("other")).unwrap().unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let s = Arc::clone(&seen);
    let _server = lock
        .serve(move |request| {
            let instance::Request::Review(m) = request else { panic!() };
            s.lock().unwrap().push(m.sent);
            Err("no".into())
        })
        .unwrap();
    let before = instance::uptime();
    let out = Command::new(env!("CARGO_BIN_EXE_nyx")).args(["review", "finish", "r_1"]).env("NYX_PANE", "1:1").env("NYX_SOCKET", instance::socket_path(&w.top.join("other"))).output().unwrap();
    assert_eq!(refused(&out), (4, "nyx review: no".into()));
    let sent = seen.lock().unwrap()[0].unwrap();
    assert!(sent + Duration::from_millis(1) >= before && sent <= instance::uptime(), "{before:?} {sent:?}");
}

/// Exit status 2 says that nothing was sent, and 4 that nothing changed, also
/// of a review with many parts.
#[test]
fn an_import_is_there_as_a_whole_or_not_at_all() {
    let _spawning = nyx_pty::spawn_lock();
    let w = World::new("import");
    w.says(&["start", "--agent", "lead"], "");
    w.says(&["contributor", "r_1", "--name", "perf"], "");
    for id in ["a", "b", "c"] {
        w.says(&["add", "r_1", "--json", "-"], &finding(id, 1, json!([{"kind": "file", "path": "src/order.ts", "start": 1, "end": 1}])).to_string());
    }
    let text = w.says(&["export", "r_1"], "");
    let changes = w.changes.lock().unwrap().len();

    // The last finding is within all bounds, but with its lines and their
    // files it is more than one message holds.
    let mut long: Value = serde_json::from_str(&text).unwrap();
    let path = |i: usize| format!("{i}{}", "p".repeat(1000));
    let last = &mut long["findings"][2];
    last["finding"]["evidence"] = json!("e".repeat(16 << 10));
    last["finding"]["locations"] = (0..10).map(|i| diff_at(&path(i), "new", 1, 2)).collect();
    last["bindings"] = (0..10).map(|i| json!({"state": "bound", "old_path": path(i), "new_path": path(i), "text": "x".repeat(2000), "digest": "0".repeat(16)})).collect();
    let (status, why) = refused(&w.run(&["import", "-"], &long.to_string()));
    assert!(status == 2 && why.contains("findings[2]: with the text of its locations"), "{why}");
    assert_eq!((w.reviews().len(), w.changes.lock().unwrap().len()), (1, changes), "nothing was sent");

    w.full.store(2, Ordering::Relaxed);
    assert_eq!(refused(&w.run(&["import", "-"], &text)), (4, "nyx review: there is no more room; nothing of the review is kept".into()));
    assert_eq!(w.reviews().len(), 1);
    w.full.store(3, Ordering::Relaxed);
    assert_eq!(w.says(&["import", "-"], &text), "r_3");
    assert_eq!(w.reviews()[1].items, w.reviews()[0].items);
}

/// An id is one of whoever asks: by the token, as for the other commands, or
/// by name.
#[test]
fn a_contributor_asks_for_the_repair_of_its_own_findings() {
    let _spawning = nyx_pty::spawn_lock();
    let w = World::new("request");
    w.says(&["start"], "");
    let token = w.says(&["contributor", "r_1", "--name", "perf"], "");
    let mut theirs = finding("same", 1, json!([]));
    theirs["title"] = json!("Of the contributor");
    w.says(&["add", "r_1", "--json", "-"], &finding("same", 1, json!([])).to_string());
    w.says(&["add", "r_1", "--as", &token, "--json", "-"], &theirs.to_string());
    let title = |args: &[&str]| w.says(&[&["request", "r_1"], args].concat(), "").lines().find_map(|l| l.strip_prefix("## 1. ").map(String::from)).unwrap();
    assert_eq!(title(&["same"]), "Title of same");
    assert_eq!((title(&["same", "--as", &token]), title(&["perf/same"])), ("Of the contributor".into(), "Of the contributor".into()));
    let (status, why) = refused(&w.run(&["request", "r_1", "same", "--as", "c_0"], ""));
    assert!(status == 4 && why.contains("no contributor of r_1 has this token"), "{why}");
    // No name and no id that a command would take for an option.
    assert_eq!(refused(&w.run(&["add", "r_1", "--json", "-"], &finding("--json", 1, json!([])).to_string())).0, 2);
    assert_eq!(refused(&w.run(&["contributor", "r_1", "--name=-x"], "")).0, 2);
    assert_eq!(refused(&w.run(&["start", "--agent=-x"], "")).0, 2);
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
    let want = "r_1\tReview of feat against main\tfinished\tfeat against main\t1\na\thigh\topen\tunverified\tstale\tsrc/checkout.ts:60-61\tTitle of a";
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

/// Several reviewers of one branch, as the documentation has it: a parent that
/// starts the review and lets two others in, findings that come one by one,
/// two that contradict each other about the same lines, places in a renamed
/// file and on a line that is gone, a working tree that goes on changing, what
/// is said of the findings after, the request to repair two of them, and all
/// of it once more from a file.
#[test]
fn two_contributors_review_a_branch_from_start_to_repair() {
    let _spawning = nyx_pty::spawn_lock();
    let w = World::new("whole");
    w.git(&["mv", "src/order.ts", "src/orders.ts"]);
    w.commit("src/orders.ts", &lines(30, &[(20, "twenty();")]).replace("line 5;\n", ""));
    assert_eq!(w.says(&["start", "--base", "main", "--title", "Checkout", "--agent", "lead"], ""), "r_1");
    let join = |name: &str, role: &str| {
        let said: Value = serde_json::from_str(&w.says(&["contributor", "r_1", "--name", name, "--role", role, "--json"], "")).unwrap();
        assert_eq!((&said["review"], &said["name"]), (&json!("r_1"), &json!(name)));
        said["token"].as_str().unwrap().to_string()
    };
    let (safety, perf) = (join("safety", "correctness"), join("perf", "speed"));
    assert_ne!(safety, perf);
    // Each from a pane of its own, and by the same id.
    let (me, one, two) = ((std::process::id(), 1), (std::process::id(), 2), (std::process::id(), 3));
    let add = |pane, token: &str, finding: &Value| {
        let out = w.run_in(pane, &["add", "r_1", "--as", token, "--json", "-"], &finding.to_string());
        assert_eq!((out.status.code(), err(&out)), (Some(0), String::new()));
        w.reviews()[0].items.len()
    };
    let mut high = finding("submit", 1, json!([diff_at("src/checkout.ts", "new", 60, 61)]));
    (high["title"], high["impact"]) = (json!("Submitting twice creates two orders"), json!("A second click creates a second order."));
    assert_eq!(add(one, &safety, &high), 1, "there before anybody else has found anything");
    let mut low = finding("submit", 1, json!([diff_at("src/checkout.ts", "new", 61, 61)]));
    (low["title"], low["impact"], low["severity"], low["confidence"]) = (json!("A second submit creates no second order"), json!("The server drops a duplicate order; only a request is lost."), json!("low"), json!("possible"));
    assert_eq!(add(two, &perf, &low), 2);
    let renamed = finding("renamed", 1, json!([diff_at("src/order.ts", "new", 19, 19)]));
    assert_eq!(add(two, &perf, &renamed), 3);
    let own = finding("gone", 1, json!([diff_at("src/orders.ts", "old", 5, 5), {"kind": "file", "path": "src/checkout.ts", "start": 70, "end": 70}]));
    assert_eq!(w.says(&["add", "r_1", "--json", "-"], &own.to_string()), "added gone");

    let listed = |review: &str| -> Value { serde_json::from_str(&w.says(&["list", review, "--json"], "")).unwrap() };
    let all = listed("r_1");
    let of = |all: &Value, field: &str| all["findings"].as_array().unwrap().iter().map(|f| f[field].clone()).collect::<Vec<_>>();
    assert_eq!(of(&all, "ref"), ["safety/submit", "perf/submit", "perf/renamed", "gone"]);
    assert_eq!(of(&all, "duplicates"), [json!(["perf/submit"]), json!(["safety/submit"]), json!([]), json!([])], "shown together");
    assert_eq!((of(&all, "reviewer")[1].clone(), of(&all, "impact")[1].clone()), (json!("perf"), low["impact"].clone()), "and each in its own words");
    assert_eq!((of(&all, "severity"), of(&all, "status")), (vec![json!("high"), json!("low"), json!("high"), json!("high")], vec![json!("open"); 4]));
    let states = |review: &str| listed(review)["findings"].as_array().unwrap().iter().map(|f| f["locations"][0]["state"].as_str().unwrap().to_string()).collect::<Vec<_>>();
    assert_eq!(states("r_1"), ["resolved"; 4], "in a renamed file by its old name, and on a line that is gone, too");
    let text = all.to_string() + &w.says(&["list", "r_1"], "") + &w.says(&["export", "r_1"], "");
    assert!(!text.contains(&safety) && !text.contains(&perf), "no token is ever told again");
    assert_eq!(all["reviewers"], json!([{"name": "lead"}, {"name": "safety", "role": "correctness"}, {"name": "perf", "role": "speed"}]));

    // The branch goes on: only the finding whose lines changed is stale.
    w.commit("src/checkout.ts", &lines(80, &[(12, "price();"), (60, "submit();"), (61, "submitOnce();")]));
    assert_eq!(states("r_1"), ["stale", "stale", "resolved", "resolved"]);
    w.git(&["reset", "-q", "--hard", "HEAD~1"]);
    // Not committed, it changes the one place that is of a file, and no line of
    // the branch.
    std::fs::write(w.work().join("src/checkout.ts"), lines(80, &[(12, "price();"), (60, "other();"), (61, "submit();"), (70, "working();")])).unwrap();
    assert_eq!(states("r_1"), ["resolved"; 4]);
    assert_eq!(listed("r_1")["findings"][3]["locations"][1]["state"], "stale");
    w.git(&["checkout", "-q", "."]);
    assert_eq!(listed("r_1")["findings"][3]["locations"][1]["state"], "resolved");

    // Who may say what of them.
    let no = |pane, args: &[&str]| refused(&w.run_in(pane, args, ""));
    assert!(no(one, &["add", "r_1", "--as", "c_00", "--json", "/dev/null"]).0 == 2, "what is not valid is not even asked");
    let unknown = refused(&w.run_in(me, &["add", "r_1", "--as", "c_00", "--json", "-"], &high.to_string()));
    assert_eq!(unknown, (4, "nyx review: no contributor of r_1 has this token; the pane that started r_1 gets one with nyx review contributor".into()));
    assert_eq!(no(two, &["status", "r_1", "safety/submit", "resolved", "--as", &perf]), (4, "nyx review: safety/submit is of another reviewer; a contributor changes only its own findings".into()));
    assert_eq!(no(one, &["contributor", "r_1", "--name", "more", "--role", "x"]).0, 4);
    assert_eq!(no(me, &["contributor", "r_1", "--name", "PERF"]).0, 4);
    assert_eq!(no(me, &["contributor", "r_1", "--name", "person"]).0, 2);
    for word in ["dismissed", "acknowledged"] {
        assert_eq!(no(me, &["status", "r_1", "gone", word]), (4, format!("nyx review: only the person says that a finding is {word}, in the Git panel")));
    }
    assert_eq!(no(me, &["status", "r_1", "submit", "resolved"]), (4, "nyx review: several reviewers have a finding submit: say which, as in safety/submit or perf/submit".into()));
    assert_eq!(no(me, &["status", "r_1", "gone", "assigned"]).0, 2, "to whom?");
    assert_eq!((no(me, &["status", "r_1", "none", "resolved"]).0, no(me, &["request", "r_1", "none"]).0), (4, 4));

    assert_eq!(w.says(&["finish", "r_1"], ""), "finished r_1 with 4 findings");
    let late = refused(&w.run_in(one, &["add", "r_1", "--as", &safety, "--json", "-"], &finding("late", 1, json!([])).to_string()));
    assert_eq!(late, (4, "nyx review: r_1 is finished; start another review to add to".into()));

    // The request for the two that contradict each other.
    let request = w.says(&["request", "r_1", "safety/submit", "perf/submit"], "");
    for want in [
        "# Repair 2 findings", "## 1. Submitting twice creates two orders", "- Severity: high\n- Confidence: reproduced\n- Category: correctness\n- Probably the same issue as finding 2",
        "## 2. A second submit creates no second order", "by perf", "- Confidence: possible", "`src/checkout.ts:60-61`\n\n```\nsubmit();\nsubmit();\n```", "> Two POST requests.", "Acceptance criteria:",
        "nyx review status r_1 safety/submit resolved --note", "nyx review verify r_1 perf/submit --result passed --note",
    ] {
        assert!(request.contains(want), "no {want:?} in\n{request}");
    }
    assert!(!request.contains("Title of gone"));

    // What the commands of the request do, also now that it is finished.
    assert_eq!(w.says(&["status", "r_1", "safety/submit", "resolved", "--note", "The button waits"], ""), "safety/submit is resolved, unverified");
    let out = w.run_in(one, &["verify", "r_1", "submit", "--result", "passed", "--note", "One request now", "--as", &safety], "");
    assert_eq!(String::from_utf8_lossy(&out.stdout), "safety/submit is resolved, verified\n");
    assert_eq!(w.says(&["verify", "r_1", "perf/renamed", "--result", "failed"], ""), "perf/renamed is open, failed");
    assert_eq!(w.says(&["status", "r_1", "gone", "assigned", "--to", "Kim"], ""), "gone is assigned, unverified");
    // And what only the person does, in the panel.
    let id = nyx_review::ReviewId::parse("r_1").unwrap();
    w.service.lock().unwrap().say(&id, &[FindingId::new(2, "submit")], Status::Dismissed, None).unwrap();
    w.service.lock().unwrap().set_apart(&id, &[FindingId::new(2, "submit")], true).unwrap();
    assert_eq!(no(two, &["status", "r_1", "submit", "open", "--as", &perf]), (4, "nyx review: the person said that perf/submit is dismissed, and only they take that back".into()));
    let text = w.says(&["list", "r_1"], "");
    let rows: Vec<&str> = text.lines().skip(1).collect();
    assert_eq!(rows, [
        "safety/submit\thigh\tresolved\tverified\tresolved\tsrc/checkout.ts:60-61\tSubmitting twice creates two orders",
        "perf/submit\tlow\tdismissed\tunverified\tresolved\tsrc/checkout.ts:61\tA second submit creates no second order",
        "perf/renamed\thigh\topen\tfailed\tresolved\tsrc/order.ts:19\tTitle of renamed",
        "gone\thigh\tassigned\tunverified\tresolved\tsrc/orders.ts:5\tTitle of gone",
    ]);
    let left = w.says(&["request", "r_1"], "");
    assert!(left.starts_with("# Repair 2 findings\n") && left.contains("Title of renamed") && left.contains("Checked by lead after a repair, and it still happens"), "{left}");

    // Once more from a file, in another pane: the same but for its id.
    let file = w.top.join("review.json");
    w.says(&["export", "r_1", file.to_str().unwrap()], "");
    let imported = w.run_in(one, &["import", file.to_str().unwrap()], "");
    assert_eq!((String::from_utf8_lossy(&imported.stdout).trim_end(), err(&imported)), ("r_2", String::new()));
    let reviews = w.reviews();
    assert_eq!((&reviews[1].items, &reviews[1].reviewers, reviews[1].state), (&reviews[0].items, &reviews[0].reviewers, reviews[0].state));
    let (first, second) = (listed("r_1"), listed("r_2"));
    assert_eq!((&second["findings"], &second["origin"]), (&first["findings"], &json!("import")));
    assert_eq!(first["findings"][0]["verification_by"], "safety");
    assert_eq!((&first["findings"][1]["status_by"], &first["findings"][1]["duplicates"]), (&json!("person"), &json!([])));
    assert_eq!(no(two, &["status", "r_2", "submit", "resolved", "--as", &perf]).0, 4, "a token is of one review");
}

/// The example of the documentation, word for word: a shell runs what it says
/// to run, and prints what it says is printed.
#[test]
fn the_documentations_example_does_what_it_says() {
    let _spawning = nyx_pty::spawn_lock();
    let w = World::new("docs");
    w.commit("src/checkout.ts", &lines(80, &[(41, "submit() {"), (42, "send();"), (43, "wait();"), (44, "done();"), (45, "}")]));
    let page = include_str!("../docs/review-agents.md");
    let example = page.split("\n## ").find(|part| part.starts_with("An example\n")).unwrap();
    let blocks = |kind: &str| -> String { example.split("```").skip(1).step_by(2).filter_map(|b| b.strip_prefix(kind)?.strip_prefix('\n')).collect() };
    let (script, printed) = (blocks("sh"), blocks("text"));
    for command in ["start", "add", "contributor", "list", "finish", "status", "verify", "request", "export", "import"] {
        assert!(script.contains(&format!("nyx review {command} ")), "{command}");
    }
    let nyx = Path::new(env!("CARGO_BIN_EXE_nyx")).parent().unwrap();
    let out = Command::new("/bin/sh")
        .args(["-eu", "-c", &script])
        .current_dir(w.work())
        .env("NYX_PANE", format!("{}:1", std::process::id()))
        .env("NYX_SOCKET", instance::socket_path(&w.top.join("state")))
        .env("PATH", format!("{}:{}", nyx.display(), std::env::var("PATH").unwrap_or_default()))
        .output()
        .unwrap();
    assert_eq!((out.status.code(), err(&out)), (Some(0), String::new()));
    assert_eq!(String::from_utf8_lossy(&out.stdout), printed);
    let request = std::fs::read_to_string(w.work().join("request.md")).unwrap();
    assert!(request.starts_with("# Repair 1 finding\n") && request.contains("done();"), "{request}");
    let reviews = w.reviews();
    assert_eq!((reviews.len(), &reviews[0].items), (2, &reviews[1].items));
    assert_eq!(nyx_review::Groups::new(&reviews[0]).of(0), [0, 2], "and the two that are alike are together");
}

/// Agents copy the finding they are shown, so each one that is shown is valid.
#[test]
fn every_finding_that_agents_are_shown_is_valid() {
    let _spawning = nyx_pty::spawn_lock();
    let help = Command::new(env!("CARGO_BIN_EXE_nyx")).args(["review", "help"]).output().unwrap();
    for (name, text) in [("help", String::from_utf8(help.stdout).unwrap()), ("skill", include_str!("../skills/nyx-review/SKILL.md").into())] {
        let from = text.find("{\n").unwrap();
        let mut found = serde_json::Deserializer::from_str(&text[from..]).into_iter::<Value>();
        let finding = nyx_review::Finding::parse(found.next().unwrap().unwrap().to_string().as_bytes());
        assert!(finding.as_ref().is_ok_and(|f| f.locations.len() == 2 && f.suggestion.is_some()), "{name}: {finding:?}");
    }
}
