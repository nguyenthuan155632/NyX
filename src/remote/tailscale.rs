//! The command of Tailscale: where this Mac is in its network, and which ports
//! `tailscale serve` passes on there. `route` decides what to do with that.
//! Everything that runs it waits: not for the thread of the windows.

use std::io::Read;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

use serde_json::Value;

/// How long it has to answer.
const LIMIT: Duration = Duration::from_secs(5);

/// An app is started without the `PATH` of a shell.
const PLACES: [&str; 4] = ["/Applications/Tailscale.app/Contents/MacOS/Tailscale", "/opt/homebrew/bin/tailscale", "/usr/local/bin/tailscale", "tailscale"];

/// The command, once it was seen to work.
#[derive(Clone, Debug)]
pub struct Tailscale(PathBuf);

impl Tailscale {
    pub fn find() -> Option<Self> {
        PLACES.iter().find_map(|place| Self::at(Path::new(place)))
    }

    pub fn at(place: &Path) -> Option<Self> {
        let found = Self(place.into());
        found.run(&["--version"]).map(|_| found)
    }

    /// What it says, when it ends well and in time.
    pub fn run(&self, args: &[&str]) -> Option<String> {
        let mut command = Command::new(&self.0);
        // The program of the app opens the app instead when it has no terminal.
        command.args(args).env("TERM", "dumb");
        said(spawn(command.stdin(Stdio::null()).stderr(Stdio::null()))?, LIMIT)
    }
}

/// Not while a shell is started: neither gets what is open for the other.
fn spawn(command: &mut Command) -> Option<Child> {
    let _alone = nyx_pty::spawn_lock();
    command.stdout(Stdio::piped()).spawn().ok()
}

/// What `child` says, if it ends well within `limit`. It is ended otherwise.
fn said(mut child: Child, limit: Duration) -> Option<String> {
    let mut out = child.stdout.take()?;
    // On a thread of its own: it may say more than a pipe holds.
    let (send, read) = std::sync::mpsc::channel();
    std::thread::spawn(move || {
        let mut text = String::new();
        let _ = send.send(out.read_to_string(&mut text).ok().map(|_| text));
    });
    let until = Instant::now() + limit;
    loop {
        match child.try_wait() {
            // What it started may have the pipe still, and never let go of it.
            Ok(Some(status)) => return read.recv_timeout(until.saturating_duration_since(Instant::now())).ok().flatten().filter(|_| status.success()),
            Ok(None) if Instant::now() < until => std::thread::sleep(Duration::from_millis(20)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return None;
            }
        }
    }
}

/// Where this Mac is in its Tailscale network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Place {
    Off,
    /// It is on, and names lead nowhere there.
    Nameless,
    /// What a phone is given to connect to: the name, and then the address.
    At(Vec<String>),
}

/// Read from what `tailscale status --json` says.
pub fn place(status: &str) -> Place {
    let status: Value = serde_json::from_str(status).unwrap_or_default();
    if status["BackendState"] != "Running" {
        return Place::Off;
    }
    let me = &status["Self"];
    let name = me["DNSName"].as_str().unwrap_or_default().trim_end_matches('.');
    // It goes into a link and in front of the person.
    let good = name.contains('.') && name.len() <= 253 && name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-'));
    if !good || status["CurrentTailnet"]["MagicDNSEnabled"] == false {
        return Place::Nameless;
    }
    let ips = me["TailscaleIPs"].as_array().into_iter().flatten().filter_map(Value::as_str);
    let ip = ips.filter(|ip| ip.parse::<std::net::Ipv4Addr>().is_ok()).take(1);
    Place::At(std::iter::once(name).chain(ip).map(String::from).collect())
}

/// Who has a port of this Mac in the Tailscale network.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Taken {
    Free,
    /// It goes to the same port of this Mac, as NyX has it.
    Ours,
    /// It goes somewhere else: where.
    Other(String),
}

/// Read from what `tailscale serve status --json` says; `None` when that is
/// not understood, and nothing is to be changed.
pub fn taken(serve: &str, port: u16) -> Option<Taken> {
    let serve: Value = serde_json::from_str(serve).ok().filter(Value::is_object)?;
    let key = port.to_string();
    let public = |config: &Value| {
        let funnels = config["AllowFunnel"].as_object();
        funnels.is_some_and(|all| all.iter().any(|(at, on)| *on == true && at.ends_with(&format!(":{key}"))))
    };
    // Those that end with the terminal they were started in.
    let brief = serve["Foreground"].as_object().into_iter().flat_map(|all| all.values());
    if brief.clone().any(|config| !config["TCP"][&key].is_null()) {
        return Some(Taken::Other("what a terminal serves there".into()));
    }
    if public(&serve) || brief.clone().any(public) {
        return Some(Taken::Other("the internet, with Tailscale Funnel".into()));
    }
    let there = &serve["TCP"][&key];
    Some(match there["TCPForward"].as_str() {
        _ if there.is_null() => Taken::Free,
        Some(to) if to == ours(port) && there["TerminateTLS"].as_str().unwrap_or_default().is_empty() => Taken::Ours,
        Some(to) => Taken::Other(to.into()),
        None => Taken::Other("a web page".into()),
    })
}

/// Where NyX listens.
pub fn ours(port: u16) -> String {
    format!("127.0.0.1:{port}")
}

#[cfg(test)]
pub mod tests {
    use super::*;

    pub const STATUS: &str = include_str!("tailscale/status.json");
    pub const SERVE: &str = include_str!("tailscale/serve.json");

    #[test]
    fn a_phone_gets_the_name_and_then_the_address() {
        assert_eq!(place(STATUS), Place::At(vec!["studio.tail1234.ts.net".into(), "100.101.102.103".into()]));
        assert_eq!(place(&STATUS.replace("Running", "Stopped")), Place::Off);
        assert_eq!(place(&STATUS.replace("Running", "NeedsLogin")), Place::Off);
        assert_eq!(place(&STATUS.replace("\"MagicDNSEnabled\": true", "\"MagicDNSEnabled\": false")), Place::Nameless);
        assert_eq!(place(&STATUS.replace("studio.tail1234.ts.net.", "")), Place::Nameless);
        assert_eq!(place(&STATUS.replace("studio.tail", "a,b.tail")), Place::Nameless, "it would be two in the link");
        for unknown in ["", "{}", "[]", "Tailscale is stopped."] {
            assert_eq!(place(unknown), Place::Off, "{unknown}");
        }
    }

    #[test]
    fn a_port_is_ours_free_or_somebody_elses() {
        assert_eq!(taken(SERVE, 47600), Some(Taken::Ours));
        assert_eq!(taken(SERVE, 47601), Some(Taken::Free));
        assert_eq!(taken("{}", 47600), Some(Taken::Free));
        assert_eq!(taken(SERVE, 443), Some(Taken::Other("a web page".into())));
        assert_eq!(taken(&SERVE.replace("127.0.0.1:47600", "127.0.0.1:22"), 47600), Some(Taken::Other("127.0.0.1:22".into())));
        for unknown in ["", "[]", "No serve config"] {
            assert_eq!(taken(unknown, 47600), None, "{unknown}: nothing is known, so nothing is done");
        }
    }

    #[test]
    fn a_port_that_the_internet_reaches_is_not_ours() {
        let public = |port: u16| format!(r#"{{"TCP":{{"8443":{{"TCPForward":"127.0.0.1:8443"}}}},"AllowFunnel":{{"studio.tail1234.ts.net:{port}":true}}}}"#);
        assert!(matches!(taken(&public(8443), 8443), Some(Taken::Other(_))));
        assert_eq!(taken(&public(443), 8443), Some(Taken::Ours));
        let brief = r#"{"Foreground":{"ab12":{"TCP":{"47600":{"TCPForward":"127.0.0.1:47600"}}}}}"#;
        assert!(matches!(taken(brief, 47600), Some(Taken::Other(_))), "it ends with its terminal");
    }

    #[test]
    fn a_program_that_does_not_answer_is_not_waited_for() {
        let run = |line: &str| spawn(Command::new("/bin/sh").args(["-c", line])).unwrap();
        assert_eq!(said(run("echo yes"), LIMIT).as_deref(), Some("yes\n"));
        assert_eq!(said(run("echo no; exit 1"), LIMIT), None);
        assert_eq!(said(run("head -c 200000 /dev/zero"), LIMIT).map(|text| text.len()), Some(200_000));
        let began = Instant::now();
        assert_eq!(said(run("exec sleep 30"), Duration::from_millis(50)), None);
        assert_eq!(said(run("sleep 30 & echo yes"), Duration::from_millis(500)), None, "something else keeps the pipe");
        assert!(began.elapsed() < Duration::from_secs(10));
        assert!(Tailscale::at(Path::new("/nowhere/tailscale")).is_none());
    }
}
