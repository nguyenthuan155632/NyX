//! The request of `nyx agent`, which the hooks of Claude Code and Codex run:
//! what the agent in a pane did, and whether the person has answered what it
//! asks. The status line of Codex sends one too, with the session it shows. What it says is checked here, as it comes: anything can write to the
//! socket. `docs/agents.md` has the whole of it.

use std::os::unix::net::UnixStream;
use std::time::Duration;

use nyx_agents::limits::{self, Window};
use nyx_agents::{Agent, HookEvent, Kind, Shown, hook};
use serde_json::{Value, json};

use super::{ANSWER_WAIT, MAX_PANE_REF, MAX_REQUEST, parse_pane_ref};
use crate::pilot::kinds::{AgentKind, ancestors, kind_of_process};

pub(super) const HEADER: &str = "nyx 1 agent ";
/// So long the hook of an agent with a seat is held until the Council knows if there is
/// something to tell. Less than the hook waits itself.
const TOLD: Duration = Duration::from_millis(800);
/// Longest id of a question.
const MAX_ID: usize = 256;

/// What a hook says, or asks.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Body {
    /// The agent did something.
    Event(Box<HookEvent>),
    /// Has the question with this id an answer?
    Result(String),
    /// Its status line shows this session.
    Shown(Shown),
    /// Its status line was told that so much of the limits of the subscription is used.
    Limits(Vec<Window>),
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The app and the pane it is for, as `NYX_PANE` of the sender says, or of
    /// the Codex it is of. That only finds the way: anybody can say it.
    pub pid: u32,
    pub pane: u64,
    pub agent: Agent,
    /// The Codex in the terminal that shows the session, where the sender was
    /// started by another one: the server in the background.
    pub shows: Option<i32>,
    pub body: Body,
    /// It goes on already because a hook said so, and would end its turn now.
    pub goes_on: bool,
    pub from: From,
}

/// Who sent a request, as the system said while the sender waited: it is gone
/// soon after.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct From {
    /// The sender, what started it, and so on, each with the agent it is.
    pub line: Line,
    /// The same of the Codex that shows the session, when the sender was started
    /// by a Codex without a terminal. Empty for every other sender, which can only
    /// speak for the pane it runs in.
    pub shows: Line,
}

type Line = Vec<(i32, Option<(AgentKind, Process)>)>;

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
    pub(super) fn of(stream: &UnixStream, shows: Option<i32>) -> Self {
        let line = line(super::pilot::sender(stream));
        let agent = line.iter().find_map(|(_, agent)| *agent);
        let served = agent.is_some_and(|(kind, process)| kind == AgentKind::Codex && nyx_pty::process_terminal(process.pid).is_none());
        Self { line, shows: self::line(shows.filter(|_| served)) }
    }

    /// Which agent of the pane whose shell is `shell` sent it. `None` when it
    /// was not started there, and is not for a Codex there either.
    pub fn runs(&self, shell: u32) -> Option<Runs> {
        let codex = || runs(&self.shows, shell).filter(|runs| matches!(runs, Runs::Agent(Some(_))) && matches!(self.shows[0].1, Some((AgentKind::Codex, _))));
        codex().or_else(|| runs(&self.line, shell))
    }
}

fn line(pid: Option<i32>) -> Line {
    let line = pid.into_iter().flat_map(ancestors);
    line.map(|pid| (pid, kind_of_process(pid).and_then(|kind| Some((kind, Process::of(pid)?))))).collect()
}

fn runs(line: &[(i32, Option<(AgentKind, Process)>)], shell: u32) -> Option<Runs> {
    let end = line.iter().position(|(pid, _)| u32::try_from(*pid) == Ok(shell))?;
    // The shell can be the agent itself, where the pane was started with it.
    let line = &line[..=end];
    let Some(first) = line.iter().position(|(_, agent)| agent.is_some()) else {
        return Some(Runs::Agent(None));
    };
    // One right above it only starts it: the script of a package does.
    let above = line[first..].iter().skip_while(|(_, agent)| agent.is_some());
    let nested = above.into_iter().any(|(_, agent)| agent.is_some());
    Some(if nested { Runs::Nested } else { Runs::Agent(line[first].1.map(|(_, process)| process)) })
}

impl Ask {
    /// The answer says something that the sender has to wait for.
    pub fn waits(&self) -> bool {
        match &self.body {
            Body::Event(event) => event.agent == Agent::Claude && matches!(event.kind, Kind::PermissionAsked { .. }),
            Body::Result(_) => true,
            Body::Shown(_) | Body::Limits(_) => false,
        }
    }

    /// How long the sender waits for the event loop. `seated`: the agent has a seat in a
    /// Council, which may have something to tell it.
    pub fn waits_for(&self, seated: bool) -> Option<Duration> {
        let told = || (seated && matches!(self.body, Body::Event(_))).then_some(TOLD);
        self.waits().then_some(ANSWER_WAIT).or_else(told)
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
/// pane (a `NYX_PANE` value). `shows` is the process of the Codex there, see
/// [`Ask::shows`]. `None` when it is no such input, or too long also without what
/// is not needed.
pub fn encode(pane: &str, agent: Agent, shows: Option<i32>, input: &str, sent: Duration) -> Option<Vec<u8>> {
    parse_pane_ref(pane)?;
    let body = hook::slim(input, small).ok()?;
    let shows = shows.map(|pid| format!(" shows={pid}")).unwrap_or_default();
    let request = format!("{HEADER}{pane} {}{shows} sent={}\n{body}", agent.program(), sent.as_millis()).into_bytes();
    (request.len() <= MAX_REQUEST).then_some(request)
}

/// The request that asks what became of question `id`.
pub fn encode_result(pane: &str, agent: Agent, id: &str) -> Vec<u8> {
    format!("{HEADER}{pane} {}\n{}", agent.program(), json!({ "result": id })).into_bytes()
}

/// The request that says which session the Codex of process `pid` in `pane` shows.
pub fn encode_shown(pane: &str, pid: i32, shown: &Shown) -> Option<Vec<u8>> {
    parse_pane_ref(pane)?;
    let body = json!({ "shown": { "session": shown.session_id, "transcript": shown.transcript_path, "cwd": shown.cwd, "works": shown.works } });
    Some(format!("{HEADER}{pane} {} shows={pid}\n{body}", Agent::Codex.program()).into_bytes())
}

/// The request that says how much of its limits the agent in `pane` has used. `shows` is as
/// for [`encode`].
pub fn encode_limits(pane: &str, agent: Agent, shows: Option<i32>, windows: &[Window]) -> Option<Vec<u8>> {
    parse_pane_ref(pane)?;
    let shows = shows.map(|pid| format!(" shows={pid}")).unwrap_or_default();
    Some(format!("{HEADER}{pane} {}{shows}\n{}", agent.program(), json!({ "limits": windows })).into_bytes())
}

fn shown(body: &Value) -> Option<Shown> {
    let shown = body.get("shown")?;
    let text = |key: &str| shown.get(key).and_then(Value::as_str).filter(|text| !text.is_empty());
    Some(Shown {
        session_id: text("session").filter(|id| is_id(id))?.into(),
        transcript_path: text("transcript").map(Into::into),
        cwd: text("cwd").map(Into::into),
        works: shown.get("works").and_then(Value::as_bool),
    })
}

/// Such a request, header included. Who sent it is not in it.
pub(super) fn decode(bytes: &[u8]) -> Result<Ask, String> {
    let newline = bytes.iter().position(|&b| b == b'\n').ok_or("no request line")?;
    let line = bytes.get(HEADER.len()..newline).and_then(|line| std::str::from_utf8(line).ok()).ok_or("bad pane")?;
    let mut words = line.split(' ');
    let pane = words.next().filter(|pane| pane.len() <= MAX_PANE_REF);
    let (pid, pane) = pane.and_then(parse_pane_ref).ok_or("bad pane")?;
    let agent = words.next().and_then(Agent::from_program).ok_or("no such agent")?;
    let mut shows = None;
    for word in words {
        let (name, number) = word.split_once('=').filter(|(_, n)| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit())).ok_or("bad request line")?;
        match name {
            // When it was sent changes nothing: it happened, however late it is heard.
            "sent" => {}
            "shows" if agent == Agent::Codex => shows = Some(number.parse().map_err(|_| "bad process")?),
            _ => return Err("bad request line".into()),
        }
    }
    let body: Value = serde_json::from_slice(&bytes[newline + 1..]).map_err(|_| "the body is not JSON")?;
    let goes_on = body.get("stop_hook_active") == Some(&Value::Bool(true));
    let body = match body.get("result").and_then(Value::as_str) {
        Some(id) if body.get("hook_event_name").is_none() => Body::Result(Some(id).filter(|id| is_id(id)).ok_or("bad id")?.into()),
        None if body.get("shown").is_some() => Body::Shown(shown(&body).filter(|_| agent == Agent::Codex).ok_or("bad session")?),
        None if body.get("hook_event_name").is_none() && body.get("limits").is_some() => Body::Limits(Some(limits::read(&body["limits"])).filter(|windows| !windows.is_empty()).ok_or("bad limits")?),
        _ => Body::Event(Box::new(hook::of_value(agent, &body).map_err(|why| why.to_string())?)),
    };
    Ok(Ask { pid, pane, agent, shows, body, goes_on, from: From::default() })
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
        let bytes = encode("12:3", Agent::Claude, None, ASKS, Duration::from_millis(77)).unwrap();
        assert!(bytes.starts_with(b"nyx 1 agent 12:3 claude sent=77\n{"));
        let ask = decoded(&bytes);
        assert_eq!((ask.pid, ask.pane, ask.agent), (12, 3, Agent::Claude));
        assert!(ask.waits());
        let Body::Event(event) = ask.body else { panic!("no event") };
        assert_eq!(*event, hook::parse(Agent::Claude, ASKS).unwrap());
        // Codex shows its question once the hook is over, so nobody waits.
        assert!(!decoded(&encode("12:3", Agent::Codex, None, ASKS, Duration::ZERO).unwrap()).waits());

        let ask = decoded(&encode_result("12:3", Agent::Claude, "toolu_01ABC"));
        assert!(ask.waits());
        assert_eq!(ask.body, Body::Result("toolu_01ABC".into()));
    }

    #[test]
    fn only_an_agent_with_a_seat_waits_for_what_its_council_says() {
        let stops = |more: &str| decoded(format!("nyx 1 agent 1:2 claude\n{{\"hook_event_name\":\"Stop\"{more}}}").as_bytes());
        assert_eq!((stops("").waits_for(false), stops("").waits_for(true)), (None, Some(TOLD)));
        assert!(!stops("").goes_on && stops(",\"stop_hook_active\":true").goes_on && !stops(",\"stop_hook_active\":false").goes_on);
        let asks = decoded(&encode("12:3", Agent::Claude, None, ASKS, Duration::ZERO).unwrap());
        assert_eq!((asks.waits_for(false), asks.waits_for(true)), (Some(ANSWER_WAIT), Some(ANSWER_WAIT)));
        let shown = decoded(&encode_shown("12:3", 7, &Shown { session_id: "s".into(), ..Shown::default() }).unwrap());
        assert_eq!(shown.waits_for(true), None);
    }

    #[test]
    fn what_is_no_event_or_too_long_is_not_sent() {
        let with = |field: &str, text: &str| serde_json::json!({ "hook_event_name": "Stop", field: text }).to_string();
        assert_eq!(encode("12:3", Agent::Claude, None, "nonsense", Duration::ZERO), None);
        assert_eq!(encode("junk", Agent::Claude, None, ASKS, Duration::ZERO), None);
        assert_eq!(encode("12:3", Agent::Claude, None, &with("last_assistant_message", &"x".repeat(MAX_REQUEST)), Duration::ZERO), None);
        assert!(encode("12:3", Agent::Claude, None, &with("tool_response", &"x".repeat(MAX_REQUEST)), Duration::ZERO).is_some(), "what a tool gave back is left out");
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
            "nyx 1 agent 1:2 claude shows=7\n{\"hook_event_name\":\"Stop\"}",
            "nyx 1 agent 1:2 codex shows=\n{\"hook_event_name\":\"Stop\"}",
            "nyx 1 agent 1:2 codex shows=99999999999\n{\"hook_event_name\":\"Stop\"}",
            "nyx 1 agent 1:2 codex\n{\"shown\":{}}",
            "nyx 1 agent 1:2 claude\n{\"shown\":{\"session\":\"s\"}}",
            "nyx 1 agent 1:2 claude\n{\"limits\":[]}",
            "nyx 1 agent 1:2 claude\n{\"limits\":{\"minutes\":300}}",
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
        let from = From::of(&here, None);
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
        let runs = |line: &[_], shell| From { line: line.to_vec(), shows: Vec::new() }.runs(shell);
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

    #[test]
    fn what_the_status_line_of_codex_shows_arrives() {
        for shown in [
            Shown { session_id: "s".into(), transcript_path: Some("/t/s.jsonl".into()), cwd: Some("/w".into()), works: Some(true) },
            Shown { session_id: "s".into(), ..Shown::default() },
        ] {
            let ask = decoded(&encode_shown("12:3", 77, &shown).unwrap());
            assert!(!ask.waits());
            assert_eq!((ask.pid, ask.pane, ask.shows, ask.body), (12, 3, Some(77), Body::Shown(shown)));
        }
        assert_eq!(decoded(&encode("12:3", Agent::Codex, Some(77), ASKS, Duration::ZERO).unwrap()).shows, Some(77));
    }

    #[test]
    fn what_a_status_line_says_of_the_limits_arrives() {
        let windows = vec![Window::new(300, 12.0, Some(1_798_866_000), None).unwrap(), Window::new(10_080, 66.0, None, Some("Opus")).unwrap()];
        for (agent, shows) in [(Agent::Claude, None), (Agent::Codex, Some(77))] {
            let ask = decoded(&encode_limits("12:3", agent, shows, &windows).unwrap());
            assert!(!ask.waits());
            assert_eq!((ask.pid, ask.pane, ask.agent, ask.shows, ask.body), (12, 3, agent, shows, Body::Limits(windows.clone())));
        }
        assert_eq!(encode_limits("junk", Agent::Claude, None, &windows), None);
    }

    #[test]
    fn the_server_of_codex_speaks_for_the_codex_in_the_pane() {
        let codex = |pid| (pid, Some((AgentKind::Codex, Process { pid, started: (1, 0) })));
        let claude = |pid| (pid, Some((AgentKind::Claude, Process { pid, started: (1, 0) })));
        let is = |pid| Some(Runs::Agent(Some(Process { pid, started: (1, 0) })));
        // The hook, and the server that ran it. The pane has the shell 5.
        let from = |shows: &[_]| From { line: vec![(9, None), codex(8)], shows: shows.to_vec() }.runs(5);
        assert_eq!(from(&[codex(7), (5, None), (2, None)]), is(7));
        assert_eq!(from(&[codex(7), codex(6), (5, None)]), is(7), "through the script of the package");
        assert_eq!(from(&[codex(7), (4, None)]), None, "it is in another pane");
        assert_eq!(from(&[codex(7), (6, None), claude(3), (5, None)]), None, "another agent runs it");
        assert_eq!((from(&[(7, None), (5, None)]), from(&[claude(7), (5, None)]), from(&[])), (None, None, None), "it is no Codex");
        // Nobody else can: this is a program without a Codex above it.
        let (here, _there) = UnixStream::pair().unwrap();
        assert_eq!(From::of(&here, Some(std::process::id() as i32)).shows, []);
    }
}
