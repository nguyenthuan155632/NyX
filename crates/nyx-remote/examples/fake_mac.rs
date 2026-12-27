//! A Mac that is not NyX, to try the app for the phone with: a small workspace
//! that changes by itself, with an agent that asks something now and then.
//!
//! ```text
//! cargo run -p nyx-remote --example fake_mac -- [port] [name]
//! ```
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

use nyx_remote::{Host, Kind, Layout, Notice, Options, Pane, Server, State, Tab, Window, Workspace, pairing_link};

const PORT: u16 = 47600;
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
    let mut args = std::env::args().skip(1);
    let port = args.next().map_or(Ok(PORT), |port| port.parse()).map_err(io::Error::other)?;
    let name = args.next().unwrap_or_else(|| "Fake Mac".into());

    let (sender, wakes) = mpsc::channel();
    let host = Arc::new(FakeMac { workspace: Mutex::new(workspace()), wake: Mutex::new(sender.clone()) });
    let store = std::env::temp_dir().join("nyx-fake-mac").join("devices.json");
    println!("paired phones: {}", store.display());
    let options = Options { port, store, mac_name: name.clone(), nyx_version: env!("CARGO_PKG_VERSION").into() };
    let server = Server::start(options, host.clone())?;
    let mut advert = advertise(&name, server.port())?;
    println!("{name:?} listens on port {}", server.port());

    let ticking = host.clone();
    thread::spawn(move || tick(&ticking));
    thread::spawn(move || {
        for line in io::stdin().lock().lines().map_while(Result::ok) {
            let _ = sender.send(Wake::Command(line));
        }
    });

    server.open_pairing();
    show_code(&server, &name);
    show_devices(&server);
    for wake in wakes {
        match wake {
            Wake::Changed => server.changed(),
            Wake::Notice(Notice::Paired { device }) => println!("paired: {:?} as {}", device.name, device.id),
            Wake::Notice(Notice::CodeChanged) => show_code(&server, &name),
            Wake::Notice(Notice::DevicesChanged | Notice::PeersChanged) => show_devices(&server),
            Wake::Command(command) => match command.trim() {
                "open" => {
                    server.open_pairing();
                    show_code(&server, &name);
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
    // It ends when nothing holds its input any more.
    drop(advert.stdin.take());
    advert.wait().map(drop)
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

fn show_code(server: &Server, name: &str) {
    let Some(pairing) = server.pairing() else { return };
    println!("code: {}", pairing.code);
    println!("link: {}", pairing_link(&addresses(), server.port(), &pairing.code, name));
}

fn show_devices(server: &Server) {
    let devices = server.devices();
    let list: Vec<_> = devices.iter().map(|d| format!("{:?} {}{}", d.name, d.id, if d.connected { " (connected)" } else { "" })).collect();
    println!("devices: {}", if list.is_empty() { "none".into() } else { list.join(", ") });
}

/// Have phones on the network find this, with its hosts beside it as `h`, as in
/// the pairing link: the network does not tell the one of Tailscale. The shell in between ends `dns-sd`
/// once its input closes, which it does however this program ends.
fn advertise(name: &str, port: u16) -> io::Result<Child> {
    const KEEPER: &str = r#"/usr/bin/dns-sd -R "$0" _nyx-remote._tcp . "$1" "h=$2" >/dev/null 2>&1 & read -r _; kill $!"#;
    Command::new("/bin/sh").args(["-c", KEEPER, name, &port.to_string(), &addresses().join(",")]).stdin(Stdio::piped()).spawn()
}

/// The private IPv4 addresses of this machine, the ones of Tailscale last.
fn addresses() -> Vec<String> {
    let output = Command::new("/sbin/ifconfig").output().map(|o| String::from_utf8_lossy(&o.stdout).into_owned()).unwrap_or_default();
    let found = output.lines().filter_map(|line| line.trim().strip_prefix("inet ")?.split(' ').next()?.parse::<std::net::Ipv4Addr>().ok());
    let tailscale = |ip: &std::net::Ipv4Addr| ip.octets()[0] == 100;
    let mut found: Vec<_> = found.filter(|ip| ip.is_private() || tailscale(ip)).collect();
    found.sort_by_key(tailscale);
    found.iter().map(ToString::to_string).collect()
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
    Pane { id, name: name.into(), kind, state, detail: detail.map(Into::into), since: Some(now()), question: None }
}

/// In seconds since 1970.
fn now() -> u64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs()
}
