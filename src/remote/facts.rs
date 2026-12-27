//! What a phone is told of a pane, from what NyX knows of it. A pure function:
//! `app::remote::snapshot` gathers the facts.
//!
//! How a command ended is told until the next one starts, or until the person
//! goes to the pane: it gets the focus, or its window does. A pane that had the
//! focus all along keeps it, as nobody may be at the Mac.

use std::time::Duration;

use nyx_remote::{Kind, State};

/// What an agent said of itself. Until one tells, it counts as working while it
/// has its terminal.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AgentNote {
    /// The name of its program.
    pub agent: &'static str,
    pub state: State,
    /// What it does right now, while it works.
    pub activity: Option<String>,
    /// What it asks, while it waits.
    pub question: Option<String>,
    /// Since when, in seconds since 1970.
    pub since: u64,
}

/// What NyX knows of a pane.
#[derive(Clone, Debug, PartialEq)]
pub enum Facts {
    Page { title: String, private: bool },
    File { name: String, ended: bool },
    Terminal(Terminal),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Terminal {
    /// The program of the agent that has the terminal, such as `claude`.
    pub agent: Option<&'static str>,
    pub note: Option<AgentNote>,
    /// A command runs: the shell said so, or another program has the terminal.
    pub running: bool,
    /// The program in front, or the one that was while the last command ran.
    pub program: Option<String>,
    /// That one was an agent, which has ended.
    pub was_agent: bool,
    /// How the last command ended, while that is to be told.
    pub last: Option<Last>,
    /// When what is told of it began, in seconds since 1970.
    pub since: Option<u64>,
    /// Its program could not start, or ended right after.
    pub ended: bool,
    /// It is kept on the Mac: how it is, and nothing of what it does.
    pub kept: bool,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Last {
    pub exit: Option<i32>,
    pub took: Duration,
}

/// What is told of a pane, but for its number.
#[derive(Clone, Debug, PartialEq)]
pub struct Told {
    pub name: String,
    pub kind: Kind,
    pub state: State,
    pub detail: Option<String>,
    pub since: Option<u64>,
    pub question: Option<String>,
}

impl Told {
    fn new(name: impl Into<String>, kind: Kind, state: State) -> Self {
        Self { name: name.into(), kind, state, detail: None, since: None, question: None }
    }
}

/// All that is said of a private page, wherever it is.
pub const PRIVATE: &str = "Private";

/// What is said besides of a pane that is kept there.
pub const KEPT: &str = "Kept on the Mac";

pub fn told(facts: Facts) -> Told {
    match facts {
        Facts::Terminal(terminal) if terminal.kept => {
            // An agent is told by its name, and nothing else that runs is.
            let program = terminal.program.clone().filter(|_| terminal.was_agent);
            Told { detail: Some(KEPT.into()), question: None, ..of_terminal(Terminal { program, ..terminal }) }
        }
        Facts::Page { private: true, .. } => Told::new(PRIVATE, Kind::Web, State::Idle),
        Facts::Page { title, .. } => Told::new(title, Kind::Web, State::Idle),
        Facts::File { name, ended } => Told::new(name, Kind::Editor, if ended { State::Failed } else { State::Idle }),
        Facts::Terminal(terminal) => of_terminal(terminal),
    }
}

fn of_terminal(t: Terminal) -> Told {
    let program = t.program.filter(|name| !name.is_empty());
    if t.ended {
        return Told { detail: Some("ended".into()), since: t.since, ..Told::new(program.unwrap_or_else(|| "shell".into()), Kind::Shell, State::Failed) };
    }
    if t.agent.is_some() || t.note.is_some() {
        return match t.note {
            Some(note) => Told {
                detail: note.activity,
                question: note.question.filter(|_| note.state == State::Waiting),
                since: Some(note.since),
                ..Told::new(note.agent, Kind::Agent, note.state)
            },
            None => Told { since: t.since, ..Told::new(t.agent.unwrap_or("agent"), Kind::Agent, State::Working) },
        };
    }
    if t.running {
        let name = program.clone().unwrap_or_else(|| "command".into());
        return Told { detail: program, since: t.since, ..Told::new(name, Kind::Command, State::Running) };
    }
    let Some(last) = t.last else {
        return Told::new("shell", Kind::Shell, State::Idle);
    };
    let (state, detail) = match last.exit {
        Some(code) if code != 0 => (State::Failed, format!("exit {code}")),
        _ => (State::Finished, crate::status::duration(last.took)),
    };
    // One too short to be seen in front has no name.
    let ran = if t.was_agent { Kind::Agent } else { Kind::Command };
    let (name, kind) = program.map_or(("shell".into(), Kind::Shell), |name| (name, ran));
    Told { detail: Some(detail), since: t.since, ..Told::new(name, kind, state) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn terminal(t: Terminal) -> Told {
        told(Facts::Terminal(t))
    }

    fn last(exit: Option<i32>) -> Option<Last> {
        Some(Last { exit, took: Duration::from_secs(12) })
    }

    #[test]
    fn a_private_page_is_only_private() {
        let page = |private| told(Facts::Page { title: "My bank".into(), private });
        assert_eq!(page(true), Told::new("Private", Kind::Web, State::Idle));
        assert_eq!(page(false), Told::new("My bank", Kind::Web, State::Idle));
    }

    #[test]
    fn a_file_is_told_by_its_name() {
        let file = |ended| told(Facts::File { name: "main.rs".into(), ended });
        assert_eq!(file(false), Told::new("main.rs", Kind::Editor, State::Idle));
        assert_eq!(file(true).state, State::Failed);
    }

    #[test]
    fn a_shell_at_its_prompt_is_idle() {
        assert_eq!(terminal(Terminal::default()), Told::new("shell", Kind::Shell, State::Idle));
        // Whatever was in front before that was looked at.
        let looked = Terminal { program: Some("cargo".into()), since: Some(5), ..Terminal::default() };
        assert_eq!(terminal(looked), Told::new("shell", Kind::Shell, State::Idle));
    }

    #[test]
    fn a_command_runs_under_the_name_of_its_program() {
        let runs = Terminal { running: true, program: Some("cargo".into()), since: Some(70), ..Terminal::default() };
        let told = Told { detail: Some("cargo".into()), since: Some(70), ..Told::new("cargo", Kind::Command, State::Running) };
        assert_eq!(terminal(runs.clone()), told);
        // Not known yet which.
        let told = Told { since: Some(70), ..Told::new("command", Kind::Command, State::Running) };
        assert_eq!(terminal(Terminal { program: None, ..runs }), told);
    }

    #[test]
    fn how_a_command_ended_is_told() {
        let ended = |exit, program: Option<&str>| terminal(Terminal { last: last(exit), program: program.map(String::from), since: Some(80), ..Terminal::default() });
        let told = |name: &str, kind, state, detail: &str| Told { detail: Some(detail.into()), since: Some(80), ..Told::new(name, kind, state) };
        assert_eq!(ended(Some(1), Some("cargo")), told("cargo", Kind::Command, State::Failed, "exit 1"));
        assert_eq!(ended(Some(0), Some("cargo")), told("cargo", Kind::Command, State::Finished, "12s"));
        assert_eq!(ended(None, None), told("shell", Kind::Shell, State::Finished, "12s"));
        assert_eq!(ended(Some(130), None), told("shell", Kind::Shell, State::Failed, "exit 130"));
    }

    #[test]
    fn an_agent_in_front_works() {
        let agent = Terminal { agent: Some("claude"), running: true, program: Some("node".into()), since: Some(90), ..Terminal::default() };
        assert_eq!(terminal(agent), Told { since: Some(90), ..Told::new("claude", Kind::Agent, State::Working) });
    }

    #[test]
    fn an_agent_that_ended_is_still_told_as_one() {
        let ended = Terminal { program: Some("claude".into()), was_agent: true, last: last(Some(0)), since: Some(99), ..Terminal::default() };
        assert_eq!(terminal(ended.clone()), Told { detail: Some("12s".into()), since: Some(99), ..Told::new("claude", Kind::Agent, State::Finished) });
        assert_eq!(terminal(Terminal { last: None, ..ended }), Told::new("shell", Kind::Shell, State::Idle), "once the person was there");
    }

    #[test]
    fn what_an_agent_says_of_itself_comes_first() {
        let note = |state| AgentNote { agent: "codex", state, activity: None, question: Some("Delete it?".into()), since: 95 };
        let with = |state| terminal(Terminal { agent: Some("codex"), note: Some(note(state)), running: true, since: Some(90), ..Terminal::default() });
        let told = Told { question: Some("Delete it?".into()), since: Some(95), ..Told::new("codex", Kind::Agent, State::Waiting) };
        assert_eq!(with(State::Waiting), told);
        assert_eq!(with(State::Finished), Told { state: State::Finished, question: None, ..told }, "a question is only of one that waits");
        // Before it was seen in front.
        let works = AgentNote { activity: Some("Running make".into()), ..note(State::Working) };
        let told = terminal(Terminal { note: Some(works), ..Terminal::default() });
        assert_eq!((&*told.name, told.kind, told.detail.as_deref()), ("codex", Kind::Agent, Some("Running make")));
    }

    #[test]
    fn of_a_pane_that_is_kept_only_how_it_is_is_told() {
        let kept = |t: Terminal| terminal(Terminal { kept: true, ..t });
        let told = |name: &str, kind, state| Told { detail: Some(KEPT.into()), ..Told::new(name, kind, state) };
        let note = AgentNote { agent: "claude", state: State::Waiting, activity: None, question: Some("Delete it?".into()), since: 95 };
        assert_eq!(kept(Terminal { note: Some(note), ..Terminal::default() }), Told { since: Some(95), ..told("claude", Kind::Agent, State::Waiting) });
        assert_eq!(kept(Terminal { running: true, program: Some("cargo".into()), ..Terminal::default() }), told("command", Kind::Command, State::Running));
        assert_eq!(kept(Terminal { program: Some("cargo".into()), last: last(Some(1)), ..Terminal::default() }), told("shell", Kind::Shell, State::Failed));
        assert_eq!(kept(Terminal { program: Some("claude".into()), was_agent: true, last: last(Some(0)), ..Terminal::default() }), told("claude", Kind::Agent, State::Finished));
        assert_eq!(kept(Terminal::default()), told("shell", Kind::Shell, State::Idle));
    }

    #[test]
    fn a_program_that_could_not_start_failed() {
        let told = terminal(Terminal { ended: true, running: true, agent: Some("claude"), since: Some(3), ..Terminal::default() });
        assert_eq!(told, Told { detail: Some("ended".into()), since: Some(3), ..Told::new("shell", Kind::Shell, State::Failed) });
    }
}
