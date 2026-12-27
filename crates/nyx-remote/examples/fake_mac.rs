//! A Mac that is not NyX, to try the app for the phone with: a small workspace
//! that changes by itself, with an agent that asks something now and then.
//!
//! ```text
//! cargo run -p nyx-remote --example fake_mac -- [--tailscale] [port] [name]
//! ```
//!
//! Without the flag only a debug build of the app reaches it: from the emulator,
//! or from a phone behind `adb reverse tcp:47601 tcp:47601`. With it, phones of
//! the same tailnet do: Tailscale forwards the port to it until it ends.
//!
//! It says what happens on its output, and takes commands on its input:
//! `open` and `close` for pairing, `devices`, and `quit`. The paired phones are
//! kept in the folder for temporary files, so they stay paired when it is
//! started again.

use std::io::{self, BufRead};
use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use serde_json::Value;

use nyx_remote::{Host, Kind, Layout, Notice, Options, Pane, Server, State, Tab, Window, Workspace, pairing_link};

/// Not the one of NyX, which may be running beside this.
const PORT: u16 = 47601;
const TAILSCALE: &str = "/Applications/Tailscale.app/Contents/MacOS/Tailscale";
/// How long the agent works before it asks.
const WORK: Duration = Duration::from_secs(8);
const AGENT: u64 = 11;

/// What wakes the main thread.
enum Wake {
    Changed,
    Notice(Notice),
    Command(String),
}

struct FakeMac {
    workspace: Mutex<Workspace>,
    wake: Mutex<Sender<Wake>>,
}

impl FakeMac {
    fn wake(&self, wake: Wake) {
        let _ = self.wake.lock().unwrap().send(wake);
    }

    fn works(&self) -> bool {
        let workspace = self.workspace.lock().unwrap();
        let mut panes = workspace.windows.iter().flat_map(|w| &w.tabs).flat_map(|t| &t.panes);
        panes.any(|pane| pane.id == AGENT && pane.state == State::Working)
    }

    /// Change the agent, and say whether it was in state `from`.
    fn agent(&self, from: State, to: State, question: Option<&str>) -> bool {
        let mut workspace = self.workspace.lock().unwrap();
        let mut panes = workspace.windows.iter_mut().flat_map(|w| &mut w.tabs).flat_map(|t| &mut t.panes);
        let Some(agent) = panes.find(|pane| pane.id == AGENT && pane.state == from) else { return false };
        agent.state = to;
        agent.since = Some(now());
        agent.question = question.map(Into::into);
        true
    }
}

impl Host for FakeMac {
    fn workspace(&self) -> Result<Workspace, String> {
        Ok(self.workspace.lock().unwrap().clone())
    }

    fn new_tab(&self, window: u64) -> Result<(), String> {
        println!("request: new tab in window {window}");
        {
            let mut workspace = self.workspace.lock().unwrap();
            let id = 100 + workspace.windows.iter().map(|w| w.tabs.len() as u64).sum::<u64>();
            let window = workspace.windows.iter_mut().find(|w| w.id == window).ok_or_else(|| format!("there is no window {window}"))?;
            window.tabs.push(tab(id, "New tab", "~", None, Layout::Pane { pane: id }, vec![pane(id, "shell", Kind::Shell, State::Idle, None)]));
        }
        self.wake(Wake::Changed);
        Ok(())
    }

    fn answer(&self, pane: u64, text: &str) -> Result<(), String> {
        println!("request: answer {text:?} into pane {pane}");
        if pane != AGENT || !self.agent(State::Waiting, State::Working, None) {
            return Err(format!("pane {pane} does not wait for an answer"));
        }
        self.wake(Wake::Changed);
        Ok(())
    }

    fn notice(&self, what: Notice) {
        self.wake(Wake::Notice(what));
    }
}

fn main() -> io::Result<()> {
    let (flags, args): (Vec<_>, Vec<_>) = std::env::args().skip(1).partition(|arg| arg.starts_with("--"));
    if let Some(flag) = flags.iter().find(|flag| *flag != "--tailscale") {
        return Err(io::Error::other(format!("no flag {flag}: there is only --tailscale")));
    }
    let mut args = args.into_iter();
    let port = args.next().map_or(Ok(PORT), |port| port.parse()).map_err(io::Error::other)?;
    let name = args.next().unwrap_or_else(|| "Fake Mac".into());

    let (sender, wakes) = mpsc::channel();
    let host = Arc::new(FakeMac { workspace: Mutex::new(workspace()), wake: Mutex::new(sender.clone()) });
    let store = std::env::temp_dir().join("nyx-fake-mac").join("devices.json");
    println!("paired phones: {}", store.display());
    let options = Options { port, store, mac_name: name.clone(), nyx_version: env!("CARGO_PKG_VERSION").into() };
    let server = Server::start_on_loopback(options, host.clone())?;
    let route = if flags.is_empty() { None } else { Some(Route::open(server.port())?) };
    let hosts = route.as_ref().map_or_else(|| vec!["127.0.0.1".into(), "10.0.2.2".into()], |route| route.hosts.clone());
    println!("{name:?} listens on port {} of 127.0.0.1", server.port());

    let ticking = host.clone();
    thread::spawn(move || tick(&ticking));
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            let _ = sender.send(Wake::Command(line));
        }
    });

    server.open_pairing();
    show_code(&server, &hosts, &name);
    show_devices(&server);
    for wake in wakes {
        match wake {
            Wake::Changed => server.changed(),
            Wake::Notice(Notice::Paired { device }) => println!("paired: {:?} as {}", device.name, device.id),
            Wake::Notice(Notice::CodeChanged) => show_code(&server, &hosts, &name),
            Wake::Notice(Notice::DevicesChanged | Notice::PeersChanged) => show_devices(&server),
            Wake::Command(command) => match command.trim() {
                "open" => {
                    server.open_pairing();
                    show_code(&server, &hosts, &name);
                }
                "close" => {
                    server.close_pairing();
                    println!("pairing is closed");
                }
                "devices" => show_devices(&server),
                "quit" => break,
                "" => {}
                other => println!("no command {other:?}: open, close, devices or quit"),
            },
        }
    }
    server.stop();
    route.map_or(Ok(()), Route::close)
}

/// The agent works, asks, and waits for as long as it takes.
fn tick(host: &FakeMac) {
    const QUESTIONS: [&str; 3] = ["Run the database migration on staging?", "Delete the 3 old branches?", "The tests pass 🎉 Commit?"];
    for question in QUESTIONS.iter().cycle() {
        while !host.works() {
            thread::sleep(Duration::from_millis(200));
        }
        thread::sleep(WORK);
        host.agent(State::Working, State::Waiting, Some(question));
        println!("the agent asks: {question}");
        host.wake(Wake::Changed);
    }
}

fn show_code(server: &Server, hosts: &[String], name: &str) {
    let Some(pairing) = server.pairing() else { return };
    println!("code: {}", pairing.code);
    println!("link: {}", pairing_link(hosts, server.port(), &pairing.code, name));
}

fn show_devices(server: &Server) {
    let devices = server.devices();
    let list: Vec<_> = devices.iter().map(|d| format!("{:?} {}{}", d.name, d.id, if d.connected { " (connected)" } else { "" })).collect();
    println!("devices: {}", if list.is_empty() { "none".into() } else { list.join(", ") });
}

/// The way from the tailnet to this program.
struct Route {
    /// Where this machine is in the tailnet: its name, then its address.
    hosts: Vec<String>,
    keeper: Child,
}

impl Route {
    /// Have Tailscale forward `port`. No other route is touched, and one that
    /// has the port already is left alone.
    fn open(port: u16) -> io::Result<Self> {
        let status = tailscale(&["status", "--json"])?;
        let me = &status["Self"];
        let name = me["DNSName"].as_str().unwrap_or_default().trim_end_matches('.');
        let ip = me["TailscaleIPs"].as_array().into_iter().flatten().filter_map(Value::as_str).find(|ip| ip.contains('.'));
        let hosts: Vec<String> = [Some(name), ip].into_iter().flatten().filter(|host| !host.is_empty()).map(Into::into).collect();
        if hosts.is_empty() {
            return Err(io::Error::other("Tailscale is not connected on this Mac"));
        }
        if tailscale(&["serve", "status", "--json"])?["TCP"].get(port.to_string()).is_some() {
            return Err(io::Error::other(format!("Tailscale forwards port {port} already: choose another one")));
        }
        // The shell outlives this program, however that ends, and closes the
        // route once nothing holds its input any more.
        const KEEPER: &str = r#"trap '' INT TERM HUP
"$0" serve --bg "--tcp=$1" "tcp://127.0.0.1:$1" >/dev/null || exit 1
echo open
read -r _
"$0" serve "--tcp=$1" off >/dev/null"#;
        let mut shell = Command::new("/bin/sh");
        shell.args(["-c", KEEPER, TAILSCALE, &port.to_string()]).env("TERM", "dumb").stdin(Stdio::piped()).stdout(Stdio::piped());
        let mut keeper = shell.spawn()?;
        let mut line = String::new();
        if let Some(output) = keeper.stdout.take() {
            io::BufReader::new(output).read_line(&mut line)?;
        }
        if line.trim() != "open" {
            keeper.wait()?;
            return Err(io::Error::other("Tailscale did not forward the port"));
        }
        Ok(Self { hosts, keeper })
    }

    fn close(mut self) -> io::Result<()> {
        drop(self.keeper.stdin.take());
        self.keeper.wait().map(drop)
    }
}

/// What the command line of Tailscale answers, as JSON.
fn tailscale(args: &[&str]) -> io::Result<Value> {
    let output = Command::new(TAILSCALE).args(args).env("TERM", "dumb").stdin(Stdio::null()).output()?;
    if !output.status.success() {
        return Err(io::Error::other(String::from_utf8_lossy(&output.stderr).trim().to_owned()));
    }
    serde_json::from_slice(&output.stdout).map_err(io::Error::other)
}

fn workspace() -> Workspace {
    let split = |first, second| Layout::Split { vertical: true, ratio: 0.5, first: Box::new(first), second: Box::new(second) };
    let api = tab(
        1,
        "api-server",
        "~/code/api-server",
        Some("fix/login-timeout"),
        split(Layout::Pane { pane: AGENT }, Layout::Pane { pane: 12 }),
        vec![pane(AGENT, "agent", Kind::Agent, State::Working, None), pane(12, "dev server", Kind::Command, State::Running, Some("pnpm dev"))],
    );
    let web = tab(2, "web", "~/code/web", Some("main"), Layout::Pane { pane: 21 }, vec![pane(21, "tests", Kind::Command, State::Finished, Some("all passed"))]);
    Workspace { windows: vec![Window { id: 1, number: 1, tabs: vec![api, web] }] }
}

fn tab(id: u64, title: &str, folder: &str, branch: Option<&str>, layout: Layout, panes: Vec<Pane>) -> Tab {
    Tab { id, title: title.into(), folder: Some(folder.into()), branch: branch.map(Into::into), layout, panes }
}

fn pane(id: u64, name: &str, kind: Kind, state: State, detail: Option<&str>) -> Pane {
    Pane { id, name: name.into(), kind, state, detail: detail.map(Into::into), since: Some(now()), question: None, ask: None }
}

/// In seconds since 1970.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}
