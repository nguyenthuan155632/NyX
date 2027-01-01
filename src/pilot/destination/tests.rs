//! Which programs are agents, and which of them is meant.

use super::*;
use crate::pilot::kinds::kind_of;

fn args(words: &[&str]) -> Vec<String> {
    words.iter().map(|w| w.to_string()).collect()
}

fn dest(pane: u64, kind: AgentKind) -> Dest {
    Dest { agent: Agent { pane, job: Job::stand_in(kind, pane as i32) }, label: format!("{} {pane}", kind.name()) }
}

#[test]
fn an_agent_is_known_by_its_program_and_no_other_word() {
    use AgentKind::*;
    for (name, words, kind) in [
        (Some("claude"), &["claude"][..], Some(Claude)),
        (Some("codex"), &["codex", "resume"], Some(Codex)),
        // A link, or a file named after its version.
        (Some("2.1.0"), &["/Users/me/.local/bin/claude", "-c"], Some(Claude)),
        (Some("node"), &["node", "/opt/homebrew/bin/codex"], Some(Codex)),
        (Some("node"), &["/usr/local/bin/node", "--no-warnings", "/x/codex.js"], Some(Codex)),
        (Some("bun"), &["bun", "/x/claude"], Some(Claude)),
        // One that is only told of it, or named much like it.
        (Some("vim"), &["vim", "claude"], None),
        (Some("node"), &["node", "server.js", "claude"], None),
        (Some("claude-helper"), &["claude-helper"], None),
        (Some("zsh"), &["-zsh"], None),
        (None, &[], None),
    ] {
        assert_eq!(kind_of(name, &args(words)), kind, "{words:?}");
    }
}

#[test]
fn a_draft_goes_to_the_agent_it_is_about_or_the_only_one() {
    let (a, b) = (dest(1, AgentKind::Claude), dest(2, AgentKind::Codex));
    let both = [a.clone(), b.clone()];
    let to = |live: &[Dest], chosen: Option<&Dest>, origins: &[u64]| match super::to(live, chosen, origins.iter().copied()) {
        To::Nobody => "nobody".to_string(),
        To::Ask => "ask".into(),
        To::One(d) => d.label.clone(),
        To::Gone(d) => format!("gone {}", d.label),
    };
    assert_eq!(to(&[], None, &[1]), "nobody");
    assert_eq!(to(&both[..1], None, &[]), "Claude 1");
    // Several, and nothing says which.
    assert_eq!(to(&both, None, &[]), "ask");
    assert_eq!(to(&both, None, &[9]), "ask");
    // The one a target is from; from both, the person says.
    assert_eq!(to(&both, None, &[2, 2]), "Codex 2");
    assert_eq!(to(&both, None, &[9, 1]), "Claude 1");
    assert_eq!(to(&both, None, &[1, 2]), "ask");
    // What was chosen stays, also when it is gone and another is there.
    assert_eq!(to(&both, Some(&b), &[1]), "Codex 2");
    assert_eq!(to(&both[..1], Some(&b), &[1]), "gone Codex 2");
}

#[test]
fn another_job_in_the_same_pane_is_not_the_one_chosen() {
    let chosen = dest(1, AgentKind::Claude);
    for other in [Job::stand_in(AgentKind::Claude, 7), Job::stand_in(AgentKind::Codex, 1), Job { started: (2, 0), ..chosen.agent.job }] {
        let now = [Dest { agent: Agent { pane: 1, job: other }, label: String::new() }];
        assert_eq!(to(&now, Some(&chosen), [1].into_iter()), To::Gone(&chosen));
    }
}

/// Of an agent that is several processes any can be seen first.
#[test]
fn another_process_of_an_agent_that_runs_is_not_another_agent() {
    let mut child = std::process::Command::new("/bin/sleep").arg("30").spawn().unwrap();
    let pid = child.id() as i32;
    let agent = Job { kind: AgentKind::Claude, group: 5, pid, started: nyx_pty::process_started(pid).unwrap() };
    let beside = Job { pid: 1, started: (1, 0), ..agent };
    assert!(!agent.is_replaced_by(agent) && !agent.is_replaced_by(beside));
    assert!(agent.is_replaced_by(Job { group: 6, ..beside }) && agent.is_replaced_by(Job { kind: AgentKind::Codex, ..beside }));
    child.kill().unwrap();
    child.wait().unwrap();
    assert!(agent.is_replaced_by(beside), "a script started the next one");
}

#[test]
fn agents_that_would_be_called_the_same_are_told_apart() {
    let place = |project: &str, (window, tab, pane): (usize, usize, usize), kind| Place {
        agent: Agent { pane: (window * 100 + tab * 10 + pane) as u64, job: Job::stand_in(kind, 1) },
        project: project.into(),
        window,
        tab,
        pane,
    };
    use AgentKind::*;
    let places = [
        place("api", (1, 1, 1), Claude),
        place("api", (1, 1, 2), Codex),
        place("web", (1, 2, 1), Claude),
        place("web", (1, 3, 1), Claude),
        place("web", (1, 3, 2), Claude),
        place("", (2, 1, 1), Claude),
        // Another window has a tab of the same name, and one has two.
        place("api", (2, 2, 1), Claude),
        place("web", (3, 1, 1), Codex),
        place("web", (3, 4, 1), Codex),
    ];
    let labels: Vec<String> = labelled(&places).into_iter().map(|d| d.label).collect();
    assert_eq!(
        labels,
        [
            "Claude · api",
            "Codex · api",
            "Claude · web · tab 2",
            "Claude · web · tab 3, pane 1",
            "Claude · web · tab 3, pane 2",
            "Claude · window 2",
            "Claude · window 2 · api",
            "Codex · window 3 · web · tab 1",
            "Codex · window 3 · web · tab 4"
        ]
    );
    // Also when it is the only one that runs.
    assert_eq!(labelled(&places[6..7])[0].label, "Claude · window 2 · api");
}

/// Ended with the test, however that ends.
struct Child(std::process::Child);

impl Drop for Child {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

/// An editor on its way there is a copy of who opens it first, and then has the
/// name of before and no arguments: neither is taken for nothing.
#[test]
fn what_an_agent_is_starting_is_not_taken_for_nothing() {
    use std::io::{Read, Write};
    use std::os::unix::process::CommandExt;
    const HOUR: Duration = Duration::from_secs(3600);
    let sleep = |name: &str, group: i32| {
        let mut command = std::process::Command::new("/bin/sleep");
        command.arg0(name).arg("60").process_group(group);
        command
    };
    let agent = Child(sleep("claude", 0).spawn().unwrap());
    let group = agent.0.id() as i32;
    for _ in 0..20 {
        assert_eq!(beside(group, HOUR), Beside::Nothing);
        let (mut says, told) = std::io::pipe().unwrap();
        let (go, mut lets) = std::io::pipe().unwrap();
        let mut editor = sleep("vim", group);
        // It is ended when nobody lets it go on, as the test failed.
        // SAFETY: alarm, write and read may be called after a fork.
        unsafe {
            editor.pre_exec(move || {
                libc::alarm(30);
                (&told).write_all(&[0])?;
                (&go).read_exact(&mut [0])
            });
        }
        let opened = std::thread::spawn(move || Child(editor.spawn().unwrap()));
        says.read_exact(&mut [0]).unwrap();
        assert_eq!(beside(group, HOUR), Beside::Starting);
        assert_eq!(beside(group, Duration::ZERO), Beside::Nothing, "one that stays a copy is no editor");
        lets.write_all(&[0]).unwrap();
        while beside(group, HOUR) != Beside::Editor {
            assert_ne!(beside(group, HOUR), Beside::Nothing);
        }
        drop(opened.join().unwrap());
    }
}
