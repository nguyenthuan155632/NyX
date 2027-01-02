use std::path::PathBuf;

use serde_json::Value;

use super::super::world::stand_in::Panes;
use super::super::world::{Does, Sits};
use super::*;
use crate::instance::agent::From;
use crate::instance::council::Said;

const OWN: u32 = 2;

fn process(pid: i32) -> Process {
    Process { pid, started: (1, 0) }
}

/// This process, which runs, as the one of an agent.
fn runs() -> Process {
    Process::of(std::process::id() as i32).unwrap()
}

type Link = (i32, Option<(Program, Process)>);

fn plain(pid: i32) -> Link {
    (pid, None)
}

fn is(program: Program, process: Process) -> Link {
    (process.pid, Some((program, process)))
}

fn ask(way: Way, pane: u64, line: Vec<Link>, thread: Option<&str>) -> Ask {
    let sender = line.first().map(|(pid, _)| process(*pid));
    let said = Said { thread: thread.map(String::from), ..Said::default() };
    Ask { pane: Some((OWN, pane)), way, said, body: Value::Null, from: From { line, shows: Vec::new() }, sender }
}

/// Pane 7 with the shell 5 and pane 8 with the shell 6. Each may show a thread of Codex.
fn panes(shows: &[(u64, &str)]) -> Panes {
    let mut panes = Panes::default();
    panes.shells.extend([(7, 5), (8, 6)]);
    for (pane, thread) in shows {
        let sits = Sits { agent: AgentKind::Codex, process: Some(runs()), session: Some((*thread).into()), model: None, folder: Some(PathBuf::from("/w")), does: Does::Rests, shown: Some(0), began: None };
        panes.sits.insert(*pane, sits);
    }
    panes
}

fn agent(who: Who) -> Asks {
    match who {
        Who::Agent(asks) => asks,
        other => panic!("{other:?}"),
    }
}

fn bound(asks: &Asks) -> Binding {
    Binding { via: asks.via.clone(), sure: asks.sure, pane: asks.pane.unwrap_or(0), process: None }
}

const CLAUDE: Program = Program::Claude;
const CODEX: Program = Program::Codex;

#[test]
fn claude_code_is_the_process_above_the_command() {
    let world = panes(&[]);
    let one = agent(who(&ask(Way::Command, 7, vec![plain(90), plain(80), is(CLAUDE, process(70)), plain(5)], None), OWN, &world));
    assert_eq!((one.agent, one.sure, one.pane), (AgentKind::Claude, Sure::Process, Some(7)));
    // Two of them are two processes, and each has its own seat. What one says it is called
    // changes nothing.
    let two = agent(who(&ask(Way::Command, 8, vec![plain(91), is(CLAUDE, process(71)), plain(6)], Some("other")), OWN, &world));
    assert_eq!(bound(&one).holds(&one), Holds::Yes(Sure::Process));
    assert_eq!((bound(&one).holds(&two), bound(&two).holds(&one)), (Holds::No, Holds::No));
    // It cannot speak for a pane in which it does not run.
    assert_eq!(who(&ask(Way::Command, 8, vec![plain(90), is(CLAUDE, process(70)), plain(5)], None), OWN, &world), Who::Nobody);
    // Nor for another NyX.
    let mut other = ask(Way::Command, 7, vec![plain(90), is(CLAUDE, process(70)), plain(5)], None);
    other.pane = Some((3, 7));
    assert_eq!(who(&other, OWN, &world), Who::Nobody);
    other.pane = None;
    assert_eq!(who(&other, OWN, &world), Who::Nobody);
}

#[test]
fn an_agent_that_an_agent_runs_has_no_seat() {
    let world = panes(&[(7, "t1")]);
    for (way, line) in [
        (Way::Command, vec![plain(90), is(CLAUDE, process(80)), plain(75), is(CLAUDE, process(70)), plain(5)]),
        (Way::Command, vec![plain(90), is(CODEX, process(80)), plain(75), is(CLAUDE, process(70)), plain(5)]),
        (Way::Person, vec![plain(90), is(CLAUDE, process(80)), plain(75), is(CODEX, process(70)), plain(5)]),
    ] {
        assert_eq!(who(&ask(way, 7, line, Some("t1")), OWN, &world), Who::Nested);
    }
}

#[test]
fn a_shell_without_an_agent_is_the_person() {
    let world = panes(&[]);
    for way in [Way::Command, Way::Person] {
        assert_eq!(who(&ask(way, 7, vec![plain(90), plain(5), plain(2)], None), OWN, &world), Who::Person(7));
        // One with an agent above is not, whatever it asks for.
        assert!(matches!(who(&ask(way, 7, vec![plain(90), is(CLAUDE, process(70)), plain(5)], None), OWN, &world), Who::Agent(_)));
        // And one that left its shell is nobody.
        assert_eq!(who(&ask(way, 7, vec![plain(90)], None), OWN, &world), Who::Nobody);
    }
}

/// Both sessions run in one server in the background, which the first one started in pane 7.
fn call(server: i32, thread: &str) -> Ask {
    let line = vec![plain(server), is(CODEX, process(60)), is(CODEX, process(61)), plain(5)];
    Ask { pane: None, ..ask(Way::Tool, 7, line, Some(thread)) }
}

#[test]
fn two_codex_with_one_server_in_the_background_are_two() {
    let world = panes(&[(7, "t1"), (8, "t2")]);
    let (one, two) = (agent(who(&call(40, "t1"), OWN, &world)), agent(who(&call(41, "t2"), OWN, &world)));
    // By the processes both are in pane 7. By the thread each is where it is shown.
    assert_eq!((one.pane, two.pane), (Some(7), Some(8)));
    assert_eq!((one.sure, two.sure), (Sure::Client, Sure::Client));
    assert_eq!(bound(&one).holds(&one), Holds::Yes(Sure::Client));
    assert_eq!((bound(&one).holds(&two), bound(&two).holds(&one)), (Holds::No, Holds::No));
    // One that is on no screen has no pane, so no code fits it.
    assert_eq!(agent(who(&call(42, "t3"), OWN, &world)).pane, None);
}

#[test]
fn a_server_that_codex_did_not_start_says_nothing() {
    let world = panes(&[(7, "t1")]);
    for line in [
        // From a shell of the person, and of an agent.
        vec![plain(40), plain(39), plain(5)],
        vec![plain(40), plain(39), is(CODEX, process(60)), plain(5)],
        vec![plain(40), is(CLAUDE, process(60)), plain(5)],
        vec![is(CODEX, process(40)), is(CODEX, process(60)), plain(5)],
        vec![],
    ] {
        assert_eq!(who(&ask(Way::Tool, 7, line, Some("t1")), OWN, &world), Who::Nobody);
    }
    let mut nameless = call(40, "t1");
    nameless.said.thread = None;
    assert_eq!(who(&nameless, OWN, &world), Who::Nobody);
}

#[test]
fn a_new_server_of_the_same_thread_follows_only_one_that_is_gone() {
    let world = panes(&[(7, "t1")]);
    let first = agent(who(&call(40, "t1"), OWN, &world));
    let second = agent(who(&call(41, "t1"), OWN, &world));
    let mut binding = bound(&first);
    assert_eq!(binding.holds(&second), Holds::NewServer);
    assert!(binding.may_follow(&second), "process 40 does not run");
    binding.via = Via::Server { server: Some(runs()), thread: "t1".into() };
    assert!(!binding.may_follow(&second), "the old one still does");
    binding.via = Via::Server { server: None, thread: "t1".into() };
    assert!(binding.may_follow(&second), "there was none yet");
    // Nor when the thread is not on the screen of its pane any more.
    let away = agent(who(&call(41, "t1"), OWN, &panes(&[(8, "t1")])));
    assert!(!bound(&first).may_follow(&away));
}

#[test]
fn a_subagent_of_codex_has_another_thread_and_no_seat() {
    let world = panes(&[(7, "t1")]);
    let first = agent(who(&call(40, "t1"), OWN, &world));
    let mut sub = call(43, "t9");
    sub.said.helper = true;
    let sub = agent(who(&sub, OWN, &world));
    assert!(sub.helper && sub.pane.is_none());
    assert_eq!(bound(&first).holds(&sub), Holds::No);
}

#[test]
fn codex_in_its_shell_is_known_by_its_own_word_only() {
    let world = panes(&[(7, "t1")]);
    let line = || vec![plain(90), is(CODEX, process(60)), plain(5)];
    let typed = agent(who(&ask(Way::Command, 7, line(), Some("t1")), OWN, &world));
    assert_eq!((typed.sure, typed.pane, typed.agent), (Sure::Typed, Some(7), AgentKind::Codex));
    assert_eq!(who(&ask(Way::Command, 7, line(), None), OWN, &world), Who::Nobody, "it did not say who it is");
    // Of a thread that is not shown there it has no pane, and cannot join.
    assert_eq!(agent(who(&ask(Way::Command, 7, line(), Some("t2")), OWN, &world)).pane, None);
    // What it says by its word counts no more when the seat was known better.
    let tool = agent(who(&call(40, "t1"), OWN, &world));
    assert_eq!(bound(&tool).holds(&typed), Holds::Yes(Sure::Typed));
    assert_eq!(bound(&typed).holds(&tool), Holds::Surer);
    // Through the server in the background it is the Codex that shows the session.
    let mut served = ask(Way::Command, 7, vec![plain(90), is(CODEX, process(50))], Some("t1"));
    served.from.shows = vec![is(CODEX, process(60)), plain(5)];
    assert_eq!(agent(who(&served, OWN, &world)).pane, Some(7));
}

#[test]
fn a_process_that_ended_holds_nothing() {
    let gone = Binding { via: Via::Process { agent: process(70) }, sure: Sure::Process, pane: 7, process: Some(process(70)) };
    assert!(gone.is_gone());
    assert!(!Binding { process: Some(runs()), ..gone.clone() }.is_gone());
    assert!(!Binding { process: None, ..gone }.is_gone(), "one that cannot be told");
}
