//! The request of `nyx agent`, which the hooks of Claude Code and Codex run:
//! what the agent in a pane did, and whether the person has answered what it
//! asks. What it says is checked here, as it comes: anything can write to the
//! socket. `docs/agents.md` has the whole of it.

use std::os::unix::net::UnixStream;
use std::time::Duration;

use nyx_agents::{Agent, HookEvent, Kind, hook};
use serde_json::Value;

use super::{MAX_PANE_REF, MAX_REQUEST, parse_pane_ref};
use crate::pilot::kinds::{AgentKind, ancestors, kind_of_process};

pub(super) const HEADER: &str = "nyx 1 agent ";
/// Longest id of a question.
const MAX_ID: usize = 256;

/// What a hook says, or asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    /// The agent did something.
    Event(Box<HookEvent>),
    /// Has the question with this id an answer?
    Result(String),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The app and the pane it is for, as `NYX_PANE` of the sender says. That
    /// only finds the way: anybody can say it.
    pub pid: u32,
    pub pane: u64,
    pub agent: Agent,
    pub body: Body,
    pub from: From,
}

/// Who sent a request, as the system said while the sender waited: it is gone
/// soon after.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct From {
    /// The sender, what started it, and so on, each with the agent it is.
    pub line: Vec<(i32, Option<(AgentKind, Process)>)>,
}

/// The agent a hook was run by.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Runs {
    /// The one in the terminal, or one that cannot be told.
    Agent(Option<Process>),
    /// One that this one runs itself, such as `claude -p` in a script. What it
    /// does is a step of the other, and not the conversation of the pane.
    Nested,
}

/// A process, and no later one with its number.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Process {
    pub pid: i32,
    pub started: (u64, u64),
}

impl Process {
    pub fn of(pid: i32) -> Option<Self> {
        Some(Self { pid, started: nyx_pty::process_started(pid)? })
    }

    pub fn runs(self) -> bool {
        !nyx_pty::is_zombie(self.pid) && nyx_pty::process_started(self.pid) == Some(self.started)
    }
}

impl From {
    pub(super) fn of(stream: &UnixStream) -> Self {
        let line = super::pilot::sender(stream).into_iter().flat_map(ancestors);
        Self { line: line.map(|pid| (pid, kind_of_process(pid).and_then(|kind| Some((kind, Process::of(pid)?))))).collect() }
    }

    /// Which agent of the pane whose shell is `shell` sent it. `None` when it
    /// was not started there.
    pub fn runs(&self, shell: u32) -> Option<Runs> {
        let end = self.line.iter().position(|(pid, _)| u32::try_from(*pid) == Ok(shell))?;
        // The shell can be the agent itself, where the pane was started with it.
        let line = &self.line[..=end];
        let Some(first) = line.iter().position(|(_, agent)| agent.is_some()) else {
            return Some(Runs::Agent(None));
        };
        // One right above it only starts it: the script of a package does.
        let above = line[first..].iter().skip_while(|(_, agent)| agent.is_some());
        let nested = above.into_iter().any(|(_, agent)| agent.is_some());
        Some(if nested { Runs::Nested } else { Runs::Agent(line[first].1.map(|(_, process)| process)) })
    }
}

impl Ask {
    /// The answer says something that the sender has to wait for.
    pub fn waits(&self) -> bool {
        match &self.body {
            Body::Event(event) => event.agent == Agent::Claude && matches!(event.kind, Kind::PermissionAsked { .. }),
            Body::Result(_) => true,
        }
    }
}

/// How it is with a question, as the app answers it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Told {
    /// It is asked: ask again.
    Pending(String),
    /// What the hook has to print.
    Decision(String),
    /// It is not asked any more, or not of a phone.
    Gone,
}

impl Told {
    pub fn body(&self) -> String {
        match self {
            Told::Pending(id) => format!("pending {id}"),
            Told::Decision(json) => format!("decision\n{json}"),
            Told::Gone => "gone".into(),
        }
    }

    /// What is not understood ends the wait.
    pub fn parse(body: &str) -> Self {
        if let Some(id) = body.strip_prefix("pending ").filter(|id| is_id(id)) {
            return Told::Pending(id.into());
        }
        body.strip_prefix("decision\n").map_or(Told::Gone, |json| Told::Decision(json.into()))
    }
}

fn is_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= MAX_ID && !id.contains(char::is_control)
}

/// The text of the small file at `path` that says what a subagent was started for. A
/// link is not followed, and nothing waits for a pipe.
pub(crate) fn small(path: &std::path::Path) -> Option<String> {
    use std::io::Read;
    use std::os::unix::fs::OpenOptionsExt;
    const MOST: u64 = 64 * 1024;
    let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK).open(path).ok()?;
    file.metadata().ok().filter(std::fs::Metadata::is_file)?;
    let mut text = String::new();
    file.take(MOST + 1).read_to_string(&mut text).ok()?;
    (text.len() as u64 <= MOST).then_some(text)
}

/// The request that hands `input`, what a hook of `agent` was given, to the
/// pane (a `NYX_PANE` value). `None` when it is no such input, or too long also
/// without what is not needed.
pub fn encode(pane: &str, agent: Agent, input: &str, sent: Duration) -> Option<Vec<u8>> {
    parse_pane_ref(pane)?;
    let body = hook::slim(input, small).ok()?;
    let request = format!("{HEADER}{pane} {} sent={}\n{body}", agent.program(), sent.as_millis()).into_bytes();
    (request.len() <= MAX_REQUEST).then_some(request)
}

/// The request that asks what became of question `id`.
pub fn encode_result(pane: &str, agent: Agent, id: &str) -> Vec<u8> {
    format!("{HEADER}{pane} {}\n{}", agent.program(), serde_json::json!({ "result": id })).into_bytes()
}

/// Such a request, header included. Who sent it is not in it.
pub(super) fn decode(bytes: &[u8]) -> Result<Ask, String> {
    let newline = bytes.iter().position(|&b| b == b'\n').ok_or("no request line")?;
    let line = bytes.get(HEADER.len()..newline).and_then(|line| std::str::from_utf8(line).ok()).ok_or("bad pane")?;
    let mut words = line.split(' ');
    let pane = words.next().filter(|pane| pane.len() <= MAX_PANE_REF);
    let (pid, pane) = pane.and_then(parse_pane_ref).ok_or("bad pane")?;
    let agent = words.next().and_then(Agent::from_program).ok_or("no such agent")?;
    // When it was sent changes nothing: it happened, however late it is heard.
    if words.any(|word| !word.strip_prefix("sent=").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))) {
        return Err("bad request line".into());
    }
    let body: Value = serde_json::from_slice(&bytes[newline + 1..]).map_err(|_| "the body is not JSON")?;
    let body = match body.get("result").and_then(Value::as_str) {
        Some(id) if body.get("hook_event_name").is_none() => Body::Result(Some(id).filter(|id| is_id(id)).ok_or("bad id")?.into()),
        _ => Body::Event(Box::new(hook::of_value(agent, &body).map_err(|why| why.to_string())?)),
    };
    Ok(Ask { pid, pane, agent, body, from: From::default() })
}

#[cfg(test)]
mod tests {
    use super::super::{Request, decode_request};
    use super::*;

    const ASKS: &str = include_str!("../../crates/nyx-agents/tests/fixtures/hooks/claude/permission_request_bash.json");

    fn decoded(bytes: &[u8]) -> Ask {
        match decode_request(bytes) {
            Ok(Request::Agent(ask)) => *ask,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn what_a_hook_was_given_arrives() {
        let bytes = encode("12:3", Agent::Claude, ASKS, Duration::from_millis(77)).unwrap();
        assert!(bytes.starts_with(b"nyx 1 agent 12:3 claude sent=77\n{"));
        let ask = decoded(&bytes);
        assert_eq!((ask.pid, ask.pane, ask.agent), (12, 3, Agent::Claude));
        assert!(ask.waits());
        let Body::Event(event) = ask.body else { panic!("no event") };
        assert_eq!(*event, hook::parse(Agent::Claude, ASKS).unwrap());
        // Codex shows its question once the hook is over, so nobody waits.
        assert!(!decoded(&encode("12:3", Agent::Codex, ASKS, Duration::ZERO).unwrap()).waits());

        let ask = decoded(&encode_result("12:3", Agent::Claude, "toolu_01ABC"));
        assert!(ask.waits());
        assert_eq!(ask.body, Body::Result("toolu_01ABC".into()));
    }

    #[test]
    fn what_is_no_event_or_too_long_is_not_sent() {
        let with = |field: &str, text: &str| serde_json::json!({ "hook_event_name": "Stop", field: text }).to_string();
        assert_eq!(encode("12:3", Agent::Claude, "nonsense", Duration::ZERO), None);
        assert_eq!(encode("junk", Agent::Claude, ASKS, Duration::ZERO), None);
        assert_eq!(encode("12:3", Agent::Claude, &with("last_assistant_message", &"x".repeat(MAX_REQUEST)), Duration::ZERO), None);
        assert!(encode("12:3", Agent::Claude, &with("tool_response", &"x".repeat(MAX_REQUEST)), Duration::ZERO).is_some(), "what a tool gave back is left out");
    }

    #[test]
    fn a_bad_request_is_refused() {
        for bad in [
            "nyx 1 agent ",
            "nyx 1 agent 1:2 claude",
            "nyx 1 agent 1 claude\n{\"hook_event_name\":\"Stop\"}",
            "nyx 1 agent 1:2\n{\"hook_event_name\":\"Stop\"}",
            "nyx 1 agent 1:2 gemini\n{\"hook_event_name\":\"Stop\"}",
            "nyx 1 agent 1:2 claude sent=x\n{\"hook_event_name\":\"Stop\"}",
            "nyx 1 agent 1:2 claude later\n{\"hook_event_name\":\"Stop\"}",
            "nyx 1 agent 1:2 claude\n",
            "nyx 1 agent 1:2 claude\n[]",
            "nyx 1 agent 1:2 claude\n{}",
            "nyx 1 agent 1:2 claude\n{\"result\":\"\"}",
            "nyx 1 agent 1:2 claude\n{\"result\":\"a\\nb\"}",
            "nyx 1 agent 1:2 claude\n{\"result\":7}",
        ] {
            assert!(decode_request(bad.as_bytes()).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn how_it_is_with_a_question_is_read_as_it_was_told() {
        for told in [Told::Pending("s#1".into()), Told::Decision("{\"a\":\"b\\nc\"}".into()), Told::Gone] {
            assert_eq!(Told::parse(&told.body()), told);
        }
        for other in ["", "pending ", "what", "pendingx"] {
            assert_eq!(Told::parse(other), Told::Gone, "{other:?}");
        }
    }

    #[test]
    fn the_system_says_who_sent_it() {
        let (here, _there) = UnixStream::pair().unwrap();
        let from = From::of(&here);
        let own = std::process::id();
        assert_eq!(from.line.first().map(|(pid, _)| *pid as u32), Some(own));
        assert!(from.line.len() > 1, "and what started that");
        assert_eq!((from.runs(own), from.runs(1)), (Some(Runs::Agent(None)), None));
        let own = Process::of(own as i32).unwrap();
        assert!(own.runs() && !Process { started: (1, 1), ..own }.runs());
    }

    #[test]
    fn an_agent_that_an_agent_runs_is_not_the_one_of_the_pane() {
        let agent = |pid, kind| (pid, Some((kind, Process { pid, started: (1, 0) })));
        let runs = |line: &[_], shell| From { line: line.to_vec() }.runs(shell);
        let (claude, codex) = (AgentKind::Claude, AgentKind::Codex);
        let is = |pid| Some(Runs::Agent(Some(Process { pid, started: (1, 0) })));
        // The hook, a shell for it, the agent, the shell of the pane, NyX.
        assert_eq!(runs(&[(9, None), (8, None), agent(7, claude), (5, None), (2, None)], 5), is(7));
        // NyX was started by an agent.
        assert_eq!(runs(&[(9, None), agent(7, claude), (5, None), (2, None), agent(1, claude)], 5), is(7));
        // The script of the package starts the program.
        assert_eq!(runs(&[(9, None), agent(7, codex), agent(6, codex), (5, None)], 5), is(7));
        assert_eq!(runs(&[(9, None), agent(8, claude), (7, None), agent(6, claude), (5, None)], 5), Some(Runs::Nested));
        // The pane has no shell of its own.
        assert_eq!(runs(&[(9, None), agent(5, claude), (2, None)], 5), is(5));
        assert_eq!(runs(&[(9, None), (5, None)], 4), None);
    }
}
