//! `nyx agent`: what the hooks of Claude Code and Codex run. It hands what the
//! hook was given to the app, and for a question that the person can answer
//! from a phone it waits for the answer. For an agent with a seat in a Council it may be
//! a fixed sentence of NyX instead, that there is news (`crate::council`). It prints nothing
//! but these, and ends well whatever happens: to an agent, a hook that fails or says something else
//! can block what it does.
//!
//! The hooks of Codex run in a server that all its sessions share, and that was
//! started from any pane, or from one of a NyX that is gone. So `NYX_PANE` says
//! nothing there, and the pane is that of the Codex which shows the session, as its
//! status line found it out (`codex_bar::clients`). What a hook tells before that is
//! known is dropped: the status line tells the same of the session once it knows.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use nyx_agents::Agent;
use nyx_agents::limits::of_status;

use super::codex_bar::clients::{Client, showing};
use super::*;
use crate::instance::agent::{Told, encode, encode_limits, encode_result};

pub const HELP: &str = "\
Tell NyX what the agent in this pane does, for a paired phone

Usage:
  nyx agent claude EVENT     run by a hook of Claude Code
  nyx agent codex EVENT      run by a hook of Codex
  nyx agent claude StatusLine
                             run by the status line of Claude Code

You need not run it: nyx setup puts it into the hooks of both. It reads what the
hook is given on standard input and hands it to the app this shell runs in. When
Claude Code asks whether a tool may run, it waits for the answer from a phone and
prints it; when the question is answered in the terminal first, it ends without a
word. Outside NyX it does nothing. It always exits with 0.
";

/// In place of an event: what the status line is given comes, of which only the limits of
/// the subscription are told.
const STATUS_LINE: &str = "StatusLine";
/// Most that is read of what a hook is given.
const MAX_INPUT: u64 = 4 * 1024 * 1024;
/// How long the app may take to hear an event, and to answer one that is waited for.
pub(super) const HEARS: Duration = Duration::from_millis(1000);
const ANSWERS: Duration = Duration::from_secs(3);
/// How often it is asked for the answer of the person.
const EVERY: Duration = Duration::from_millis(300);
/// So often in a row the app does not answer before it is taken for gone.
const TRIES: usize = 3;
/// Claude Code stops the hook after an hour.
const LONGEST: Duration = Duration::from_secs(59 * 60);

pub(super) fn parse(args: &[&OsString]) -> Result<Cli, String> {
    let words: Vec<&str> = args.iter().map(|arg| arg.to_str().unwrap_or_default()).collect();
    match words[..] {
        ["help" | "-h" | "--help"] => Ok(Cli::Help(HELP)),
        ["claude", STATUS_LINE] => Ok(Cli::AgentLimits),
        // The event is in what the hook is given; the word is for the reader of
        // the settings.
        [agent, event] if !event.is_empty() => Agent::from_program(agent).map(Cli::Agent).ok_or_else(|| format!("{agent:?} is no agent: claude or codex")),
        _ => Err("usage: nyx agent claude|codex EVENT, with what the hook was given on standard input".into()),
    }
}

/// Always gives 0.
pub fn run(agent: Agent, env: impl Fn(&str) -> Option<OsString>) -> i32 {
    let print = |json: String| {
        let mut out = std::io::stdout();
        let _ = writeln!(out, "{json}").and_then(|()| out.flush());
    };
    if agent == Agent::Codex {
        tell_of_codex(&input(), showing).map(print);
        return 0;
    }
    // Without a pane there is nobody to tell: what the hook is given is not even read.
    if let (Some(pane), Some(socket)) = (env("NYX_PANE"), env("NYX_SOCKET"))
        && let Some(pane) = pane.to_str()
    {
        tell(agent, pane, Path::new(&socket), &input()).map(print);
    }
    0
}

/// Tells NyX how much of the limits is used, as the status line of Claude Code was given it.
/// Always gives 0.
pub fn run_limits(env: impl Fn(&str) -> Option<OsString>) -> i32 {
    if let (Some(pane), Some(socket)) = (env("NYX_PANE"), env("NYX_SOCKET"))
        && let Some(pane) = pane.to_str()
    {
        tell_limits(pane, Path::new(&socket), &input());
    }
    0
}

fn tell_limits(pane: &str, socket: &Path, input: &str) {
    let windows = serde_json::from_str(input).map(|state| of_status(Agent::Claude, &state)).unwrap_or_default();
    if !windows.is_empty()
        && let Some(request) = encode_limits(pane, Agent::Claude, None, &windows)
    {
        exchange(socket, &request, HEARS);
    }
}

/// What the hook was given.
fn input() -> String {
    let mut input = Vec::new();
    let _ = std::io::stdin().take(MAX_INPUT).read_to_end(&mut input);
    String::from_utf8_lossy(&input).into_owned()
}

/// Hands `input` of a hook of Codex to the pane that `showing` finds for its session,
/// and to none when it finds none. What the hook has to print, which is only ever a word of
/// the Council that the session has a seat in.
fn tell_of_codex(input: &str, showing: impl FnOnce(&str) -> Option<Client>) -> Option<String> {
    let event = nyx_agents::hook::parse(Agent::Codex, input).ok()?;
    // That comes a minute after Codex is gone, or while it shows another session. NyX
    // sees by itself when it ends.
    if event.session_id.is_empty() || matches!(event.kind, nyx_agents::Kind::SessionEnded { .. }) {
        return None;
    }
    let client = showing(&event.session_id)?;
    let (pane, socket) = client.pane()?;
    let request = encode(pane, Agent::Codex, Some(client.pid()), input, instance::uptime())?;
    match Told::parse(&exchange(socket, &request, HEARS)?) {
        Told::Decision(json) => Some(json),
        _ => None,
    }
}

/// Hands `input` over. What the hook has to print, once that is known.
fn tell(agent: Agent, pane: &str, socket: &Path, input: &str) -> Option<String> {
    let began = Instant::now();
    let request = encode(pane, agent, None, input, instance::uptime())?;
    let asks = agent == Agent::Claude && nyx_agents::hook::parse(agent, input).is_ok_and(|event| matches!(event.kind, nyx_agents::Kind::PermissionAsked { .. }));
    let mut told = Told::parse(&exchange(socket, &request, if asks { ANSWERS } else { HEARS })?);
    let mut missed = 0;
    while let Told::Pending(id) = &told {
        if began.elapsed() >= LONGEST {
            return None;
        }
        std::thread::sleep(EVERY);
        match exchange(socket, &encode_result(pane, agent, id), ANSWERS) {
            Some(body) => (told, missed) = (Told::parse(&body), 0),
            None if missed + 1 == TRIES => return None,
            None => missed += 1,
        }
    }
    match told {
        Told::Decision(json) => Some(json),
        _ => None,
    }
}

/// Sends `request` and reads the answer, within `limit`. `None` for an error too:
/// nothing can be done about it here.
pub(super) fn exchange(socket: &Path, request: &[u8], limit: Duration) -> Option<String> {
    let until = Instant::now() + limit;
    let mut stream = UnixStream::connect(socket).ok()?;
    stream.set_write_timeout(Some(limit)).ok()?;
    stream.write_all(request).ok()?;
    stream.shutdown(std::net::Shutdown::Write).ok()?;
    let (mut reply, mut piece) = (Vec::new(), [0; 4096]);
    loop {
        let left = until.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return None;
        }
        // Refused once the app closed its end: what it sent is there then.
        let _ = stream.set_read_timeout(Some(left));
        match stream.read(&mut piece) {
            Ok(0) => break,
            Ok(n) => reply.extend_from_slice(&piece[..n]),
            Err(err) if err.kind() == std::io::ErrorKind::Interrupted => {}
            Err(_) => return None,
        }
    }
    Some(String::from_utf8(reply).ok()?.strip_prefix("ok\n")?.to_string())
}

#[cfg(test)]
mod tests {
    use std::os::unix::net::UnixListener;

    use super::*;

    const ASKS: &str = include_str!("../../crates/nyx-agents/tests/fixtures/hooks/claude/permission_request_bash.json");
    const STOPS: &str = include_str!("../../crates/nyx-agents/tests/fixtures/hooks/claude/stop.json");

    /// An app that gives these answers, one to each request, and then is gone.
    /// What it was asked comes back.
    fn app(name: &str, answers: &'static [&'static str]) -> (PathBuf, std::thread::JoinHandle<Vec<String>>) {
        let socket = PathBuf::from(format!("/tmp/nyx-agent-{}-{name}.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        let path = socket.clone();
        let asked = std::thread::spawn(move || {
            let mut asked = Vec::new();
            for answer in answers {
                let (mut stream, _) = listener.accept().unwrap();
                let mut request = String::new();
                stream.read_to_string(&mut request).unwrap();
                asked.push(request);
                let _ = stream.write_all(answer.as_bytes());
            }
            let _ = std::fs::remove_file(path);
            asked
        });
        (socket, asked)
    }

    fn parsed(words: &[&str]) -> Result<Cli, String> {
        let args: Vec<OsString> = ["agent"].iter().chain(words).map(OsString::from).collect();
        super::super::parse(&args, Context { tty: false, bundled: true, launched: false })
    }

    #[test]
    fn agent_is_a_command() {
        assert_eq!(parsed(&["claude", "Stop"]), Ok(Cli::Agent(Agent::Claude)));
        assert_eq!(parsed(&["codex", "SomethingNew"]), Ok(Cli::Agent(Agent::Codex)));
        assert_eq!(parsed(&["claude", "StatusLine"]), Ok(Cli::AgentLimits));
        assert_eq!(parsed(&["--help"]), Ok(Cli::Help(HELP)));
        for bad in [&[][..], &["claude"], &["gemini", "Stop"], &["claude", ""], &["claude", "Stop", "x"]] {
            assert!(parsed(bad).is_err(), "{bad:?}");
        }
    }

    #[test]
    fn what_only_tells_is_over_with_the_answer() {
        let (socket, asked) = app("tells", &["ok\n"]);
        assert_eq!(tell(Agent::Claude, "1:2", &socket, STOPS), None);
        assert!(asked.join().unwrap()[0].starts_with("nyx 1 agent 1:2 claude sent="));
    }

    #[test]
    fn a_question_waits_for_its_answer_and_gives_it() {
        let (socket, asked) = app("waits", &["ok\npending t1", "ok\npending t1", "ok\ndecision\n{\"yes\":1}"]);
        assert_eq!(tell(Agent::Claude, "1:2", &socket, ASKS), Some("{\"yes\":1}".into()));
        assert_eq!(asked.join().unwrap()[1..], ["nyx 1 agent 1:2 claude\n{\"result\":\"t1\"}"; 2]);
    }

    #[test]
    fn a_question_that_is_gone_or_an_app_that_quit_ends_it_without_a_word() {
        let (socket, asked) = app("gone", &["ok\npending t1", "ok\ngone"]);
        assert_eq!(tell(Agent::Claude, "1:2", &socket, ASKS), None);
        asked.join().unwrap();
        let (socket, asked) = app("quits", &["ok\npending t1", "error NyX is busy\n"]);
        let began = Instant::now();
        assert_eq!(tell(Agent::Claude, "1:2", &socket, ASKS), None);
        assert!(began.elapsed() < Duration::from_secs(3), "after {TRIES} tries");
        asked.join().unwrap();
    }

    const CODEX_ASKS: &str = include_str!("../../crates/nyx-agents/tests/fixtures/hooks/codex/permission_request.json");

    #[test]
    fn a_hook_of_codex_goes_to_the_pane_that_shows_its_session() {
        let (socket, asked) = app("codex", &["ok\n"]);
        let mut session = String::new();
        let prints = tell_of_codex(CODEX_ASKS, |id| {
            session = id.into();
            Some(Client::stand_in(Some(("41:7", &socket))))
        });
        assert_eq!(prints, None, "it prints nothing, as ever");
        let event = nyx_agents::hook::parse(Agent::Codex, CODEX_ASKS).unwrap();
        assert!(!session.is_empty() && session == event.session_id);
        assert!(asked.join().unwrap()[0].starts_with("nyx 1 agent 41:7 codex shows=77 sent="));
    }

    #[test]
    fn what_a_council_has_to_say_is_printed_by_the_hooks_of_both() {
        const SAYS: &str = r#"{"decision":"block","reason":"NyX Council: news."}"#;
        let (socket, asked) = app("council", &["ok\ndecision\n{\"decision\":\"block\",\"reason\":\"NyX Council: news.\"}"; 2]);
        assert_eq!(tell(Agent::Claude, "1:2", &socket, STOPS).as_deref(), Some(SAYS));
        let codex = STOPS.replace("\"session_id\"", "\"x\"").replacen('{', "{\"session_id\":\"s\",", 1);
        assert_eq!(tell_of_codex(&codex, |_| Some(Client::stand_in(Some(("41:7", &socket))))).as_deref(), Some(SAYS));
        asked.join().unwrap();
        // Nobody with a seat: the app says what it always said, and nothing is printed.
        let (socket, asked) = app("no-seat", &["ok\n", "ok\ngone", "ok\n"]);
        assert_eq!((tell(Agent::Claude, "1:2", &socket, STOPS), tell(Agent::Claude, "1:2", &socket, STOPS)), (None, None));
        assert_eq!(tell_of_codex(&codex, |_| Some(Client::stand_in(Some(("41:7", &socket))))), None);
        asked.join().unwrap();
    }

    #[test]
    fn a_hook_of_codex_that_belongs_to_no_pane_is_dropped() {
        let socket = PathBuf::from(format!("/tmp/nyx-agent-{}-none.sock", std::process::id()));
        let _ = std::fs::remove_file(&socket);
        let listener = UnixListener::bind(&socket).unwrap();
        listener.set_nonblocking(true).unwrap();
        // Nobody knows the session, whatever `NYX_PANE` is there; or it is in another terminal.
        tell_of_codex(CODEX_ASKS, |_| None);
        tell_of_codex(CODEX_ASKS, |_| Some(Client::stand_in(None)));
        // The end is late, and what says no session is nobody's.
        let ends = CODEX_ASKS.replace("PermissionRequest", "SessionEnd");
        for input in [&*ends, r#"{"hook_event_name":"Stop"}"#, "nonsense"] {
            tell_of_codex(input, |_| Some(Client::stand_in(Some(("41:7", &socket)))));
        }
        assert!(listener.accept().is_err(), "nothing was sent");
        std::fs::remove_file(socket).unwrap();
    }

    #[test]
    fn of_what_the_status_line_is_given_only_the_limits_are_told() {
        let (socket, asked) = app("limits", &["ok\n"]);
        tell_limits("1:2", &socket, include_str!("../../scripts/fixtures/claude-statusline.json"));
        let told = r#"{"limits":[{"minutes":300,"used_pct":23,"resets_at":1738425600},{"minutes":10080,"used_pct":41,"resets_at":1738857600}]}"#;
        assert_eq!(asked.join().unwrap(), [format!("nyx 1 agent 1:2 claude\n{told}")]);
        // Without them nobody is asked: this app is gone.
        for nothing in ["{}", "nonsense", r#"{"rate_limits":{}}"#] {
            tell_limits("1:2", &socket, nothing);
        }
        assert_eq!(run_limits(|_| None), 0);
    }

    #[test]
    fn outside_nyx_it_does_nothing_at_once() {
        let began = Instant::now();
        assert_eq!(run(Agent::Claude, |_| None), 0);
        assert_eq!(tell(Agent::Claude, "1:2", Path::new("/tmp/nyx-agent-no-such.sock"), ASKS), None);
        assert!(began.elapsed() < Duration::from_millis(200));
    }
}
