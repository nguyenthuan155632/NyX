//! `nyx council` from end to end: the real binary, run as two agents run it, over a real
//! socket, to the Councils of the app and their files. Only the event loop and its windows
//! are left out. The app is a process of its own here, so it can be killed like one.
//!
//! The agents are shells under the names `claude` and `codex`: what runs in a pane is told
//! by its process, and no agent is called. Nothing is typed into a terminal. (The files of
//! the app bring their own tests along.)

#![allow(dead_code)]

/// The files of the app that Councils need.
#[path = "../src"]
mod app {
    pub mod council;
    pub mod instance;
    pub mod status;
    pub mod pilot {
        mod clean;
        pub mod kinds;
        mod unseen;
        pub mod words;
    }
}

#[path = "council_cli/agents.rs"]
mod agents;
#[path = "council_cli/nyx.rs"]
mod nyx;

use std::time::{Duration, Instant};

use serde_json::{Value, json};

use agents::{Agent, CLAUDE, CODEX, Codex, SHELL};
use app::{council, instance, pilot, status};
use nyx::{Nyx, Top};

/// The sentence of a seat has its code at the end.
fn code(began: &Value, seat: usize) -> String {
    let sentence = began["seats"][seat]["sentence"].as_str().unwrap_or_else(|| panic!("{began}"));
    sentence.trim_end_matches('.').rsplit(' ').next().unwrap().to_string()
}

struct Both {
    top: Top,
    nyx: Nyx,
    person: Agent,
    claude: Agent,
    codex: Codex,
}

/// A NyX with two agents in it, and a shell.
fn both(name: &str) -> Both {
    let top = Top::new(name);
    let nyx = Nyx::start(&top);
    let (person, claude, codex) = (Agent::shell(&top, &nyx), Agent::claude(&top, &nyx), Codex::start(&top, &nyx));
    top.panes(&[(SHELL, person.pid(), None), (CLAUDE, claude.pid(), Some("s-claude")), (CODEX, codex.pid(), Some(agents::THREAD))]);
    Both { top, nyx, person, claude, codex }
}

impl Both {
    /// Begins a Council with both.
    fn begins(&mut self, more: &str) -> String {
        let began = self.person.ok(&format!("new 'Which way to sync' --seat {CLAUDE} --seat {CODEX} {more}"));
        self.claude.ok(&format!("join {}", code(&began, 0)));
        self.codex.ok(json!({ "verb": "join", "code": code(&began, 1) }));
        began["council"].as_str().unwrap().to_string()
    }

    /// Ends NyX as a power cut does, and the agents with it. Another one starts, and the
    /// same sessions go on in its panes.
    fn killed(self) -> Self {
        let Both { top, nyx, person, claude, codex } = self;
        nyx.kill();
        drop((person, claude, codex));
        let nyx = Nyx::start(&top);
        let (person, claude, codex) = (Agent::shell(&top, &nyx), Agent::claude(&top, &nyx), Codex::start(&top, &nyx));
        top.panes(&[(SHELL, person.pid(), None), (CLAUDE, claude.pid(), Some("s-claude")), (CODEX, codex.pid(), Some(agents::THREAD))]);
        Both { top, nyx, person, claude, codex }
    }
}

const MINE: &str = r#"{"summary":"Send operations","claims":[{"kind":"solution","text":"Operations in order","why":"It is small"}]}"#;

#[test]
fn two_agents_hold_a_sealed_round_and_a_debate_and_a_kill_loses_none_of_it() {
    let mut all = both("debate");
    let id = all.begins("--mode debate");

    // The round is sealed.
    let sealed = all.claude.ok_with("propose --op op_mine", MINE);
    assert!(sealed["seq"].as_u64() > Some(0), "{sealed}");
    let inbox = all.codex.ok(json!({ "verb": "inbox" }));
    assert!(!inbox.to_string().contains("Send operations"), "{inbox}");
    let (status, refused) = all.claude.runs("approve 9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f9f", None);
    assert_eq!((status, &refused["error"]), (4, &json!("needs_person")), "an agent does not approve");
    let status = all.person.ok("status");
    assert!(status["envelopes"].as_array().is_some_and(|all| all.len() == 1) && !status.to_string().contains("Send operations"), "{status}");
    all.codex.ok(json!({ "verb": "propose", "summary": "Send states", "claims": [{ "kind": "solution", "text": "States in order", "why": "It is simple" }] }));
    let inbox = all.codex.ok(json!({ "verb": "inbox" }));
    assert!(inbox.to_string().contains("Send operations"), "it is open now: {inbox}");

    // How the claims stand to each other, and a debate about a point.
    all.claude.ok_with("map", r#"{"map":[{"mine":"a.1","theirs":"b.1","is":"conflicts","title":"What is sent"}]}"#);
    all.codex.ok(json!({ "verb": "map", "map": [{ "mine": "b.1", "theirs": "a.1", "is": "conflicts", "title": "What is sent" }] }));
    let raised = all.claude.ok("raise --title 'What goes first' --text 'Operations go first' --op op_raise");
    let point = raised["decision"].as_str().unwrap_or_else(|| panic!("{raised}")).to_string();
    let name = point.split('@').next().unwrap().to_string();
    all.codex.ok(json!({ "verb": "say", "decision": name, "kind": "counter", "text": "A state is smaller than ten operations", "brings": "claim" }));
    let stood = all.codex.says(json!({ "verb": "stand", "decision": point, "say": "object", "why": "Many small ones add up" }));
    assert_eq!(stood["ok"], true, "{stood}");

    // The person reads and decides. The wording has to be the one that is in force.
    let read = all.person.ok(&format!("read {name}"));
    assert!(read.to_string().contains("Operations go first"), "{read}");
    assert_eq!(all.person.runs(&format!("rule {name} yes"), None).0, 2, "without its wording");
    all.person.ok(&format!("rule '{point}' yes --why 'We need the order'"));
    let before = all.person.ok("log");

    let mut all = all.killed();
    let list = all.person.ok("list");
    assert_eq!((&list["councils"][0]["council"], &list["councils"][0]["state"]), (&json!(id), &json!("interrupted")), "{list}");
    let after = all.person.ok("log");
    let had = before["events"].as_array().unwrap();
    assert!(had.len() > 15 && after["events"].as_array().unwrap()[..had.len()] == had[..], "{before}\n{after}");
    // An agent is who it was, and an act that had its answer is not done twice.
    all.person.ok("resume");
    let again = all.claude.ok("raise --title 'What goes first' --text 'Operations go first' --op op_raise");
    assert_eq!((&again["again"], &again["seq"]), (&json!(true), &raised["seq"]));
    assert!(all.codex.ok(json!({ "verb": "brief" }))["brief"].as_str().unwrap().contains("seat b"));

    // All of it in one file.
    let exported = all.person.ok(&format!("export --to {}", all.top.path("out.md").display()));
    let text = std::fs::read_to_string(exported["file"].as_str().unwrap()).unwrap();
    for has in ["Which way to sync", "Operations go first"] {
        assert!(text.contains(has), "{has}: {text}");
    }
    assert_eq!(all.person.runs(&format!("export --to {}", all.top.path("out.md").display()), None).0, 1);
}

#[test]
fn killed_while_it_writes_it_has_all_that_was_said_to_be_done() {
    let mut all = both("killed");
    let id = all.begins("--mode explore");
    for round in 0..3 {
        // Both speak as fast as they can, and NyX goes somewhere in between.
        let mut talks = all.claude.begin_talk(&format!("r{round}"), 40);
        let until = Instant::now() + Duration::from_millis(250 + 130 * round);
        let mut said = Vec::new();
        for n in 0.. {
            if Instant::now() >= until {
                break;
            }
            let op = format!("op_codex_{round}_{n}");
            let answer = all.codex.says(json!({ "verb": "evidence", "args": ["add"], "title": format!("run {n}"), "shows": "it works", "text": format!("output {round} {n}"), "op": op }));
            if answer["ok"] == true {
                said.push(op);
            }
        }
        all.nyx.kill_now();
        said.extend(talks.done());
        assert!(said.len() > 2, "{said:?}");
        all = all.killed();
        all.person.ok("log");
        let log = std::fs::read_to_string(all.top.path(&format!("state/councils/{id}/log.jsonl"))).unwrap();
        for op in &said {
            assert!(log.contains(&format!("\"{op}\"")), "{op} had `ok` and is not there");
        }
        all.person.ok("resume");
        assert_eq!(all.codex.ok(json!({ "verb": "status" }))["ok"], true);
    }
}

#[test]
fn one_that_has_just_begun_is_there_after_a_kill_and_in_the_list() {
    let mut all = both("begun");
    let mut begun = Vec::new();
    for _ in 0..3 {
        let began = all.person.ok(&format!("new 'Which way' --seat {CLAUDE} --seat {CODEX}"));
        begun.push(began["council"].as_str().unwrap().to_string());
        all.nyx.kill_now();
        all = all.killed();
        let list = all.person.ok("list")["councils"].to_string();
        assert!(begun.iter().all(|id| list.contains(id)), "{begun:?}: {list}");
    }
}

#[test]
fn two_codex_are_told_apart_and_a_command_that_says_it_is_one_is_not() {
    let top = Top::new("twins");
    let nyx = Nyx::start(&top);
    let (mut person, mut one, mut two) = (Agent::shell(&top, &nyx), Codex::start(&top, &nyx), Codex::start(&top, &nyx));
    two.thread = "thread-two-0002".into();
    top.panes(&[(SHELL, person.pid(), None), (CLAUDE, one.pid(), Some(agents::THREAD)), (CODEX, two.pid(), Some("thread-two-0002"))]);
    let began = person.ok(&format!("new 'Which way' --seat {CLAUDE} --seat {CODEX}"));
    let wrong = one.says(json!({ "verb": "join", "code": code(&began, 1) }));
    assert_eq!(wrong["ok"], false, "the invitation is for the other pane: {wrong}");
    assert_eq!(one.ok(json!({ "verb": "join", "code": code(&began, 0) }))["seat"], "a");
    assert_eq!(two.ok(json!({ "verb": "join", "code": code(&began, 1) }))["seat"], "b");
    assert!(one.ok(json!({ "verb": "brief" }))["brief"].as_str().unwrap().contains("seat a"));
    assert!(two.ok(json!({ "verb": "brief" }))["brief"].as_str().unwrap().contains("seat b"));
    // A subagent has the same server and another thread, and a shell has neither.
    one.thread = "thread-of-a-subagent".into();
    assert_eq!(one.says(json!({ "verb": "stand", "decision": "d1@1", "say": "agree" }))["ok"], false);
    let (status, said) = person.runs_with("propose --json - --json", Some(MINE), &[("CODEX_THREAD_ID", agents::THREAD)]);
    assert!(status == 4 && said["ok"] == false, "{said}");
}

#[test]
fn a_hook_that_waits_ends_with_news_and_one_without_a_seat_at_once() {
    let mut all = both("wakes");
    let began = Instant::now();
    assert_eq!(all.claude.wake(), (0, String::new()), "no seat yet");
    assert!(began.elapsed() < Duration::from_secs(3));
    all.begins("--mode debate --wakes 3");
    all.claude.ok("inbox");
    all.claude.ok_with("propose", MINE);
    // It sleeps until the other has sealed as well: then a map is due.
    let waits = all.claude.begin_wake();
    std::thread::sleep(Duration::from_millis(400));
    assert!(!waits.is_over(), "{:?}", waits.end());
    all.codex.ok(json!({ "verb": "propose", "summary": "Send states", "claims": [{ "kind": "solution", "text": "States in order", "why": "It is simple" }] }));
    let (status, said) = waits.end();
    assert!(status == 2 && said.starts_with("NyX Council: ") && !said.contains("States"), "{status} {said}");
    assert!(all.person.ok("status")["wakes"]["used"].as_u64() > Some(0));
    // A newer one ends the one before, and NyX ends them all.
    let (first, second) = (all.claude.begin_wake(), all.claude.begin_wake());
    assert_eq!(first.end(), (0, String::new()));
    all.nyx.kill_now();
    assert_eq!(second.end(), (0, String::new()));
    assert_eq!(all.claude.runs("status", None).0, 3, "nobody answers");
}

#[test]
fn nothing_is_made_and_nobody_is_answered_while_it_is_off() {
    let top = Top::new("off");
    let nyx = Nyx::start_off(&top);
    let mut person = Agent::shell(&top, &nyx);
    top.panes(&[(SHELL, person.pid(), None)]);
    let (status, said) = person.runs("list", None);
    assert!(status == 2 && said["say"].as_str().unwrap().contains("preview = true"), "{said}");
    assert!(!top.path("state/councils").exists());
}

/// The app, for [`Nyx::start`]: this program again, with a folder to run in.
#[test]
#[ignore = "it is the app that the other tests start"]
fn serves_as_the_app() {
    if let Some(top) = std::env::var_os(nyx::SERVES) {
        nyx::serve(top.as_ref());
    }
}
