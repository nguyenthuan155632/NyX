//! `nyx agent`: what the hooks of Claude Code and Codex run. It hands what the
//! hook was given to the app, and for a question that the person can answer
//! from a phone it waits for the answer. It prints nothing but that, and ends
//! well whatever happens: to an agent, a hook that fails or says something else
//! can block what it does.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::time::{Duration, Instant};

use nyx_agents::Agent;

use super::*;
use crate::instance::agent::{Told, encode, encode_result};

pub const HELP: &str = "\
Tell NyX what the agent in this pane does, for a paired phone

Usage:
  nyx agent claude EVENT     run by a hook of Claude Code
  nyx agent codex EVENT      run by a hook of Codex

You need not run it: nyx setup puts it into the hooks of both. It reads what the
hook is given on standard input and hands it to the app this shell runs in. When
Claude Code asks whether a tool may run, it waits for the answer from a phone and
prints it; when the question is answered in the terminal first, it ends without a
word. Outside NyX it does nothing. It always exits with 0.
";

/// Most that is read of what a hook is given.
const MAX_INPUT: u64 = 4 * 1024 * 1024;
/// How long the app may take to hear an event, and to answer one that is waited for.
const HEARS: Duration = Duration::from_millis(1000);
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
        // The event is in what the hook is given; the word is for the reader of
        // the settings.
        [agent, event] if !event.is_empty() => Agent::from_program(agent).map(Cli::Agent).ok_or_else(|| format!("{agent:?} is no agent: claude or codex")),
        _ => Err("usage: nyx agent claude|codex EVENT, with what the hook was given on standard input".into()),
    }
}

/// Always gives 0.
pub fn run(agent: Agent, env: impl Fn(&str) -> Option<OsString>) -> i32 {
    // Without a pane there is nobody to tell: what the hook is given is not even read.
    if let (Some(pane), Some(socket)) = (env("NYX_PANE"), env("NYX_SOCKET"))
        && let Some(pane) = pane.to_str()
    {
        let mut input = Vec::new();
        let _ = std::io::stdin().take(MAX_INPUT).read_to_end(&mut input);
        if let Some(json) = tell(agent, pane, Path::new(&socket), &String::from_utf8_lossy(&input)) {
            let mut out = std::io::stdout();
            let _ = writeln!(out, "{json}").and_then(|()| out.flush());
        }
    }
    0
}

/// Hands `input` over. What the hook has to print, once that is known.
fn tell(agent: Agent, pane: &str, socket: &Path, input: &str) -> Option<String> {
    let began = Instant::now();
    let request = encode(pane, agent, input, instance::uptime())?;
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
fn exchange(socket: &Path, request: &[u8], limit: Duration) -> Option<String> {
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

    #[test]
    fn outside_nyx_it_does_nothing_at_once() {
        let began = Instant::now();
        assert_eq!(run(Agent::Claude, |_| None), 0);
        assert_eq!(tell(Agent::Claude, "1:2", Path::new("/tmp/nyx-agent-no-such.sock"), ASKS), None);
        assert!(began.elapsed() < Duration::from_millis(200));
    }
}
