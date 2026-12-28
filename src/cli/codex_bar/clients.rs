//! Which Codex on which terminal shows a session, and so in which pane it is.
//!
//! Codex does not say. A session runs in a server that all of them share, or in
//! the Codex of the terminal itself, which is then the parent of this program.
//! Otherwise it is worked out from what is known of each: the session it was
//! started for, its directory, when it started, and when something was typed in
//! its terminal. While that leaves a doubt, no pane is named.
//!
//! There is one of these programs for each session, so they keep a file for each
//! Codex that says which session has it.

use std::collections::BTreeMap;
use std::ffi::OsStr;
use std::fs;
use std::io::Write;
use std::os::unix::fs::MetadataExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nyx_pty as process;

use crate::instance;

/// What the process of a Codex is called, in a terminal or in the background.
const PROGRAM: &str = "codex";
/// A session made so soon after a Codex started is taken for its first.
const FIRST: Duration = Duration::from_secs(10);
/// Something typed is this new when it has just made Codex show or start something.
const TYPED: Duration = Duration::from_secs(5);
/// And this much newer than in any other terminal.
const APART: Duration = Duration::from_secs(1);
/// A session that was not asked for so long is not on the screen; so long too
/// one waits for others to give up a Codex.
const IDLE: Duration = Duration::from_secs(5);

/// A Codex in a terminal.
#[derive(Clone, Debug, PartialEq)]
pub struct Client {
    pid: libc::pid_t,
    started: (u64, u64),
    /// `NYX_PANE` and `NYX_SOCKET`; none in another terminal than NyX.
    pane: Option<(String, PathBuf)>,
}

impl Client {
    /// Sets the segment `key` of its pane; an empty text clears it.
    pub fn set(&self, key: &str, text: &str) {
        if let Some((pane, socket)) = &self.pane
            && let Some(request) = instance::encode_segment(pane, key, text.as_bytes())
        {
            let _ = instance::send_segment(socket, &request);
        }
    }

    fn runs(&self) -> bool {
        process::process_started(self.pid) == Some(self.started) && !process::is_zombie(self.pid)
    }

    fn began(&self) -> Duration {
        Duration::new(self.started.0, self.started.1 as u32 * 1000)
    }
}

/// What is known of a Codex to choose one by.
#[derive(Clone, Debug)]
struct Known {
    client: Client,
    args: Vec<String>,
    cwd: Option<PathBuf>,
    /// When its terminal was last read from, since 1970.
    typed: Duration,
    /// Another session has it.
    taken: bool,
}

/// The session to find a Codex for.
struct Wanted<'a> {
    id: &'a str,
    cwd: &'a Path,
    now: Duration,
    /// It has just come to the screen, or started to work.
    fresh: bool,
    /// It is known for so long that others had the time to say what is theirs.
    waited: bool,
}

/// When a session was made, since 1970: its id is a UUID of version 7.
fn made(id: &str) -> Option<Duration> {
    let digits: String = id.chars().filter(|c| *c != '-').take(13).collect();
    (digits.len() == 13 && digits.ends_with('7')).then(|| u64::from_str_radix(&digits[..12], 16).ok().map(Duration::from_millis)).flatten()
}

/// The Codex that shows the session, and whether that is certain.
fn choose(wanted: &Wanted, all: &[Known]) -> Option<(Client, bool)> {
    let found = |known: &Known, sure: bool| Some((known.client.clone(), sure));
    if let Some(known) = all.iter().find(|known| known.args.iter().any(|arg| arg == wanted.id)) {
        return found(known, true);
    }
    // With `codex -C DIR` it is in another directory than the session.
    let mut here: Vec<&Known> = all.iter().filter(|known| known.cwd.as_deref() == Some(wanted.cwd)).collect();
    if here.is_empty() {
        here = all.iter().collect();
    }
    if let [only] = here[..]
        && !only.taken
    {
        return found(only, true);
    }
    if let Some(made) = made(wanted.id) {
        // Of several, the one that started first has the session that was made first.
        let slack = Duration::from_millis(500);
        let mut new: Vec<_> = here.iter().filter(|known| !known.taken && known.client.began() <= made + slack && made.saturating_sub(known.client.began()) <= FIRST).collect();
        new.sort_by_key(|known| known.client.started);
        if let Some(first) = new.first() {
            return found(first, new.len() == 1);
        }
    }
    if let Some(known) = typed(wanted, &here) {
        return found(known, true);
    }
    let free: Vec<_> = here.iter().filter(|known| !known.taken).collect();
    match free[..] {
        [only] if wanted.waited => found(only, false),
        _ => None,
    }
}

/// The one in whose terminal something was typed just now, and in no other.
fn typed<'a>(wanted: &Wanted, here: &[&'a Known]) -> Option<&'a Known> {
    let last = here.iter().max_by_key(|known| known.typed).filter(|_| wanted.fresh)?;
    let alone = here.iter().all(|known| known.client.pid == last.client.pid || known.typed + APART <= last.typed);
    (alone && wanted.now.saturating_sub(last.typed) <= TYPED).then_some(last)
}

/// Whether these are the arguments of a Codex that a person looks at.
fn interactive(args: &[String]) -> bool {
    const OTHERS: [&str; 8] = ["exec", "e", "review", "app-server", "exec-server", "mcp", "mcp-server", "login"];
    !args.iter().skip(1).any(|arg| OTHERS.contains(&arg.as_str()))
}

/// The files that say which session has which Codex.
struct Claims(PathBuf);

impl Claims {
    fn file(&self, client: &Client) -> PathBuf {
        self.0.join(format!("{}-{}", client.pid, client.started.0))
    }

    /// The session that has `client`, as long as the program that said so runs.
    fn holder(&self, client: &Client) -> Option<String> {
        let text = fs::read_to_string(self.file(client)).ok()?;
        let (id, by) = text.trim().split_once(' ')?;
        process::process_started(by.parse().ok()?).map(|_| id.to_string())
    }

    fn take(&self, id: &str, client: &Client) {
        let file = self.file(client);
        let new = file.with_extension(std::process::id().to_string());
        let _ = fs::create_dir_all(&self.0);
        let written = fs::File::create(&new).and_then(|mut out| writeln!(out, "{id} {}", std::process::id()));
        let _ = written.and_then(|()| fs::rename(&new, &file)).inspect_err(|_| {
            let _ = fs::remove_file(&new);
        });
    }

    fn release(&self, id: &str, client: &Client) {
        if self.holder(client).is_some_and(|holder| holder == id) {
            let _ = fs::remove_file(self.file(client));
        }
    }

    /// Removes the files of what no longer runs, which nobody did when this
    /// program was killed.
    fn sweep(&self) {
        for entry in fs::read_dir(&self.0).into_iter().flatten().flatten() {
            let name = entry.file_name();
            let pid = name.to_str().and_then(|name| name.split(['-', '.']).next()?.parse().ok());
            if pid.is_some_and(|pid| process::process_started(pid).is_none()) {
                let _ = fs::remove_file(entry.path());
            }
        }
    }
}

struct Seen {
    since: Instant,
    last: Instant,
    working: bool,
    client: Option<Client>,
    sure: bool,
}

/// Knows the sessions this program was asked for, and where each is shown.
pub struct Finder {
    claims: Claims,
    seen: BTreeMap<String, Seen>,
}

impl Default for Finder {
    fn default() -> Self {
        let dir = dirs::cache_dir().unwrap_or_else(std::env::temp_dir);
        let claims = Claims(dir.join("nyx/codex-panes"));
        claims.sweep();
        Finder { claims, seen: BTreeMap::new() }
    }
}

impl Finder {
    /// Session `id`, in `cwd`, is on the screen now. The Codex it turned out not
    /// to be in, and the one it is in, when that is known.
    pub fn seen(&mut self, id: &str, cwd: &Path, working: bool) -> (Option<Client>, Option<Client>) {
        let now = Instant::now();
        let seen = self.seen.entry(id.into()).or_insert(Seen { since: now, last: now, working, client: None, sure: false });
        if now - seen.last > IDLE {
            (seen.since, seen.working) = (now, working);
        }
        seen.last = now;
        let started = working && !std::mem::replace(&mut seen.working, working);
        match seen.client.as_ref().map(|client| self.claims.holder(client)) {
            // Another session is there now.
            Some(Some(holder)) if holder != id => seen.client = None,
            // It was given up while the session was not on the screen.
            Some(None) => self.claims.take(id, seen.client.as_ref().unwrap()),
            _ => {}
        }
        let doubt = seen.client.is_some() && !seen.sure && started;
        if seen.client.is_some() && !doubt {
            return (None, seen.client.clone());
        }
        let cwd = cwd.canonicalize().unwrap_or_else(|_| cwd.into());
        let waited = now - seen.since;
        let fresh = started || waited <= Duration::from_secs(3);
        let wanted = Wanted { id, cwd: &cwd, now: since_1970(SystemTime::now()), fresh, waited: waited > IDLE };
        let all = self.claims.known(id);
        let found = match parent(&all) {
            Some(client) => Some((client, true)),
            // What was typed is all that says more than was known before.
            None if doubt => typed(&wanted, &all.iter().filter(|known| known.cwd.as_ref() == Some(&cwd)).collect::<Vec<_>>()).map(|known| (known.client.clone(), true)),
            None => choose(&wanted, &all),
        };
        let Some((client, sure)) = found else { return (None, seen.client.clone()) };
        seen.sure = sure;
        let left = seen.client.replace(client.clone()).filter(|old| *old != client);
        if let Some(left) = &left {
            self.claims.release(id, left);
        }
        self.claims.take(id, &client);
        (left, Some(client))
    }

    /// The sessions whose Codex has ended since. To be asked for now and then.
    pub fn ended(&mut self) -> Vec<(String, Client)> {
        let mut ended = Vec::new();
        self.seen.retain(|id, seen| {
            let idle = seen.last.elapsed() > IDLE;
            let Some(client) = &seen.client else { return !idle };
            if !client.runs() {
                let _ = fs::remove_file(self.claims.file(client));
                ended.push((id.clone(), client.clone()));
                return false;
            }
            if idle {
                // Something else may be on its screen: what that says replaces this.
                self.claims.release(id, client);
                return self.claims.holder(client).is_none();
            }
            true
        });
        ended
    }

    /// Gives up all of them; those that nobody else has.
    pub fn leave(&mut self) -> Vec<Client> {
        let seen = std::mem::take(&mut self.seen);
        let held = seen.into_iter().filter_map(|(id, seen)| Some((id, seen.client?)));
        let held = held.filter(|(id, client)| self.claims.holder(client).is_none_or(|holder| holder == *id));
        held.inspect(|(id, client)| self.claims.release(id, client)).map(|(_, client)| client).collect()
    }
}

fn since_1970(time: SystemTime) -> Duration {
    time.duration_since(UNIX_EPOCH).unwrap_or_default()
}

/// The Codex that runs this program, when that is one in a terminal. The server
/// in the background is a child of the Codex that started it, so what is above
/// the first Codex says nothing.
fn parent(all: &[Known]) -> Option<Client> {
    let mut pid = std::process::id() as libc::pid_t;
    for _ in 0..8 {
        pid = process::process_parent(pid).filter(|pid| *pid > 1)?;
        if process::process_name(pid).as_deref() == Some(PROGRAM) {
            return all.iter().find(|known| known.client.pid == pid).map(|known| known.client.clone());
        }
    }
    None
}

impl Claims {
    /// Every Codex there is in a terminal, as session `id` finds them.
    fn known(&self, id: &str) -> Vec<Known> {
        let clients = process::all_pids().into_iter().filter(|&pid| process::process_name(pid).as_deref() == Some(PROGRAM));
        let clients: Vec<_> = clients.filter_map(|pid| Some((pid, process::process_terminal(pid)?))).collect();
        if clients.is_empty() {
            return Vec::new();
        }
        let terminals: BTreeMap<u64, Duration> = fs::read_dir("/dev")
            .into_iter()
            .flatten()
            .flatten()
            .filter(|entry| entry.file_name().as_encoded_bytes().starts_with(b"ttys"))
            .filter_map(|entry| fs::metadata(entry.path()).ok())
            .map(|terminal| (terminal.rdev(), terminal.accessed().map(since_1970).unwrap_or_default()))
            .collect();
        clients
            .into_iter()
            .filter_map(|(pid, terminal)| {
                let args = process::process_args(pid).filter(|args| interactive(args))?;
                let [pane, socket] = process::process_env(pid, ["NYX_PANE", "NYX_SOCKET"]).unwrap_or_default();
                let pane = pane.as_deref().and_then(OsStr::to_str).map(String::from).zip(socket.map(PathBuf::from));
                let client = Client { pid, started: process::process_started(pid)?, pane };
                let taken = self.holder(&client).is_some_and(|holder| holder != id);
                Some(Known { client, args, cwd: process::process_cwd(pid), typed: terminals.get(&terminal).copied().unwrap_or_default(), taken })
            })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 1000 s after 1970, as an id.
    const ID: &str = "0000000f-4240-7000-8000-000000000001";

    fn secs(secs: f64) -> Duration {
        Duration::from_secs_f64(secs)
    }

    /// A Codex in `/work` that started at `began`, with `typed` in its terminal.
    fn known(pid: i32, began: f64, typed: f64) -> Known {
        let began = secs(began);
        let client = Client { pid, started: (began.as_secs(), began.subsec_micros().into()), pane: Some((format!("7:{pid}"), "/s".into())) };
        Known { client, args: vec!["codex".into()], cwd: Some("/work".into()), typed: secs(typed), taken: false }
    }

    fn wanted(now: f64) -> Wanted<'static> {
        Wanted { id: ID, cwd: Path::new("/work"), now: secs(now), fresh: true, waited: false }
    }

    fn chosen(wanted: &Wanted, all: &[Known]) -> Option<(i32, bool)> {
        choose(wanted, all).map(|(client, sure)| (client.pid, sure))
    }

    #[test]
    fn a_session_says_when_it_was_made() {
        assert_eq!(made(ID), Some(secs(1000.0)));
        assert_eq!(made("0000000f-4240-4000-8000-000000000001"), None, "not of version 7");
        assert_eq!(made("x"), None);
    }

    #[test]
    fn the_only_one_in_the_directory() {
        let mut other = known(2, 999.0, 1000.0);
        other.cwd = Some("/other".into());
        assert_eq!(chosen(&wanted(5000.0), &[known(1, 10.0, 20.0), other.clone()]), Some((1, true)));
        // None in the directory: it was told of another one.
        assert_eq!(chosen(&wanted(5000.0), &[other]), Some((2, true)));
        assert_eq!(chosen(&wanted(5000.0), &[]), None);
    }

    #[test]
    fn the_one_that_was_started_for_it() {
        let mut resumed = known(2, 10.0, 0.0);
        resumed.args = vec!["codex".into(), "resume".into(), ID.into()];
        assert_eq!(chosen(&wanted(1001.0), &[known(1, 999.0, 1001.0), resumed]), Some((2, true)));
    }

    #[test]
    fn of_several_the_one_that_has_just_started() {
        let old = known(1, 10.0, 1000.5);
        assert_eq!(chosen(&wanted(1001.0), &[old.clone(), known(2, 999.0, 999.0)]), Some((2, true)));
        // Two at almost the same time: the first gets the first, which is not certain.
        let (a, b) = (known(3, 998.5, 999.0), known(4, 999.5, 1000.0));
        assert_eq!(chosen(&wanted(1001.0), &[b.clone(), a.clone(), old]), Some((3, false)));
        let taken = Known { taken: true, ..a };
        assert_eq!(chosen(&wanted(1001.0), &[b, taken]), Some((4, true)));
    }

    #[test]
    fn of_old_ones_the_one_that_was_typed_in() {
        // `/new`, in one that still has its former session.
        let a = Known { taken: true, ..known(1, 10.0, 999.8) };
        let b = known(2, 20.0, 900.0);
        assert_eq!(chosen(&wanted(1001.0), &[a.clone(), b.clone()]), Some((1, true)));
        // Typed long ago, or in both: nothing is said.
        assert_eq!(chosen(&wanted(1010.0), &[a.clone(), b.clone()]), None);
        assert_eq!(chosen(&wanted(1001.0), &[a.clone(), known(2, 20.0, 999.5)]), None);
        // Later the only one that is left.
        let later = Wanted { fresh: false, waited: true, ..wanted(1010.0) };
        assert_eq!(chosen(&later, &[a, b.clone()]), Some((2, false)));
        assert_eq!(chosen(&later, &[b, known(3, 30.0, 0.0)]), None);
    }

    #[test]
    fn only_what_a_person_looks_at() {
        let args = |line: &str| line.split(' ').map(String::from).collect::<Vec<_>>();
        assert!(interactive(&args("codex")) && interactive(&args("codex --yolo resume")));
        assert!(!interactive(&args("codex app-server --listen unix://")) && !interactive(&args("codex -m x exec hello")));
    }

    #[test]
    fn a_codex_belongs_to_one_session() {
        let dir = std::env::temp_dir().join(format!("nyx-codex-panes-{}", std::process::id()));
        let _ = fs::remove_dir_all(&dir);
        let claims = Claims(dir.clone());
        let pid = std::process::id() as libc::pid_t;
        let client = Client { pid, started: process::process_started(pid).unwrap(), pane: None };
        assert_eq!(claims.holder(&client), None);
        claims.take("a", &client);
        assert_eq!(claims.holder(&client).as_deref(), Some("a"));
        claims.take("b", &client);
        claims.release("a", &client);
        assert_eq!(claims.holder(&client).as_deref(), Some("b"), "not a's to give up");
        claims.sweep();
        claims.release("b", &client);
        assert_eq!(claims.holder(&client), None);
        // One whose program was killed, of a Codex that has ended.
        fs::write(dir.join("99999999-1"), "c 99999999\n").unwrap();
        claims.sweep();
        assert_eq!(fs::read_dir(&dir).unwrap().count(), 0);
        fs::remove_dir_all(&dir).unwrap();
    }
}
