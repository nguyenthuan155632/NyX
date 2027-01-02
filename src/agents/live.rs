//! The real Codex, with this in the place of NyX: two of them in one folder, with a
//! server that was started from a pane of a NyX that is gone. It is run by hand, as it
//! needs Codex with `nyx setup codex` done and its hooks trusted, and sends two prompts
//! of a few words:
//!
//! ```sh
//! cargo build && cargo test --bin nyx codex_live -- --ignored --nocapture
//! ```
//!
//! With `NYX_LIVE_QUIET=1` it sends no prompt, and tries the rest.
//!
//! The server is one of its own, not the one that other sessions share, so that its
//! hooks and its status line are of the `nyx` that was just built.

use std::os::unix::process::CommandExt;
use std::process::{Child, Stdio};
use std::sync::{Arc, Mutex};

use nyx_pty::{Options, Pty, TermLock, WindowSize};
use nyx_remote::{AgentItem, AgentStatus};
use nyx_vt::Terminal;

use super::talks::{Posted, Talks};
use super::*;
use crate::instance::{self, Request, agent::{Body, Runs}};

struct Screen {
    term: Terminal,
    writer: nyx_pty::Writer,
}

impl nyx_pty::Sink for Screen {
    fn advance(&mut self, bytes: &[u8]) {
        self.term.advance(bytes);
        let _ = self.writer.write(self.term.take_replies());
    }
}

/// What `App` does with the requests, for the panes 1 and 2.
#[derive(Default)]
struct Nyx {
    agents: Agents,
    shells: HashMap<u64, u32>,
    log: Vec<String>,
}

impl Nyx {
    fn takes(&mut self, request: Request, began: Instant) -> instance::Answer {
        let mut log = |what: String| {
            println!("{:7.2}  {what}", began.elapsed().as_secs_f32());
            self.log.push(what);
        };
        match request {
            Request::Segment(segment) if segment.pid == std::process::id() => {
                if segment.text.is_empty() {
                    let ended = self.agents.sweep(millis());
                    log(format!("pane {}: no segment, ended: {ended:?}", segment.pane));
                }
            }
            Request::Agent(ask) if ask.pid == std::process::id() => {
                let Some(Runs::Agent(process)) = ask.from.runs(self.shells[&ask.pane]) else {
                    log(format!("pane {}: REFUSED", ask.pane));
                    return Err("this was not sent from that pane".into());
                };
                let what = match &ask.body {
                    Body::Event(event) => {
                        self.agents.hear(ask.pane, event, process, true, millis(), Instant::now());
                        format!("hook {} of {}, transcript: {}", format!("{:?}", event.kind).split([' ', '(']).next().unwrap(), event.session_id, event.transcript_path.is_some())
                    }
                    Body::Shown(shown) => {
                        self.agents.shown(ask.pane, shown, process, millis());
                        format!("shows {}, transcript: {}, works: {:?}", shown.session_id, shown.transcript_path.is_some(), shown.works)
                    }
                    Body::Result(_) => "asks".into(),
                    Body::Limits(windows) => format!("limits {windows:?}"),
                };
                let known = self.agents.of(ask.pane).unwrap();
                log(format!("pane {}: {what} -> {:?}, new: {}", ask.pane, told::status(&known.state), known.is_new()));
            }
            other => log(format!("for nobody: {other:?}").chars().take(60).collect()),
        }
        Ok(String::new())
    }

    /// What a phone gets that opens the conversation in `pane` now.
    fn view(&self, pane: u64) -> nyx_remote::AgentView {
        let known = self.agents.of(pane).unwrap();
        let talks = Talks::default();
        let posted = Posted { agent: known.state.agent, transcript: known.transcript(), new: known.is_new(), status: told::status(&known.state), ask: None, info: Default::default(), subs: Vec::new(), began: None, kept: false };
        talks.post(pane, Some(posted));
        talks.view(pane).unwrap()
    }
}

struct Codex {
    pty: Pty,
    screen: Arc<TermLock<Screen>>,
}

impl Codex {
    fn text(&self) -> String {
        let screen = self.screen.lock();
        let cell = |line: usize, col| screen.term.cell(nyx_vt::Point::new(line as i32, col)).map_or(' ', |cell| cell.ch);
        let rows = (0..screen.term.lines()).map(|line| (0..100).map(|col| cell(line, col)).collect::<String>().trim_end().to_string());
        rows.filter(|row| !row.is_empty()).collect::<Vec<_>>().join("\n")
    }
}

struct Server(Child);

impl Drop for Server {
    fn drop(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

#[test]
#[ignore = "runs the real Codex, and sends it two prompts"]
fn codex_live() {
    let began = Instant::now();
    let dir = std::env::temp_dir().canonicalize().unwrap().join(format!("nyx-codex-{}", std::process::id()));
    std::fs::create_dir_all(dir.join("work")).unwrap();
    let nyx = std::env::current_exe().unwrap().parent().unwrap().parent().unwrap().join("nyx");
    let (socket, listens) = (dir.join("nyx.sock"), dir.join("codex.sock"));
    let desk = Arc::new(Mutex::new(Nyx::default()));
    let heard = desk.clone();
    let listener = std::os::unix::net::UnixListener::bind(&socket).unwrap();
    let _server = instance::Listener::of(listener, socket.clone()).serve(move |request| heard.lock().unwrap().takes(request, began)).unwrap();

    let settings = [
        format!("mcp_servers.nyx.command={nyx:?}"),
        format!("projects.{:?}.trust_level=\"trusted\"", dir.join("work")),
        "model_reasoning_effort=\"low\"".into(),
    ];
    let set: Vec<&str> = settings.iter().flat_map(|setting| ["-c", setting]).collect();
    let log = std::fs::File::create(dir.join("server.log")).unwrap();
    let mut server = std::process::Command::new("codex");
    server.args(&set).args(["app-server", "--listen"]).arg(format!("unix://{}", listens.display()));
    // As the server on a Mac that was started days ago; its hooks run what `NYX_BIN` says.
    server.env("NYX_BIN", &nyx).env("NYX_SOCKET", &socket).env("NYX_PANE", "99999:1");
    server.stdin(Stdio::null()).stdout(log.try_clone().unwrap()).stderr(log).process_group(0).current_dir(dir.join("work"));
    let server = Server(server.spawn().unwrap());
    wait("the server listens", 20, || listens.exists());

    let open = |pane: u64| {
        let mut command = nyx_pty::Command::new("/bin/zsh");
        command.args(["-f", "-i"]).cwd(dir.join("work")).env("NYX_PANE", format!("{}:{pane}", std::process::id())).env("NYX_SOCKET", &socket).env("NYX_BIN", &nyx);
        let pty = Pty::spawn(&command, WindowSize::with_cells(100, 30, 8, 16), Options::default()).unwrap();
        let screen = Arc::new(TermLock::new(Screen { term: Terminal::new(100, 30, nyx_vt::Config::default()), writer: pty.writer() }));
        pty.attach(screen.clone(), |_| {}).unwrap();
        desk.lock().unwrap().shells.insert(pane, pty.live_shell_pid().unwrap());
        let words: Vec<String> = settings.iter().map(|setting| format!("-c '{setting}'")).collect();
        pty.write(format!("codex --remote 'unix://{}' {}\n", listens.display(), words.join(" ")).into_bytes()).unwrap();
        (Codex { pty, screen }, Instant::now())
    };
    let session = |pane: u64| desk.lock().unwrap().agents.of(pane).filter(|known| known.runs()).and_then(|known| known.state.session.clone()).map(|session| session.session_id);
    let status = |pane: u64| told::status(&desk.lock().unwrap().agents.of(pane).unwrap().state);
    let view = |pane: u64| desk.lock().unwrap().view(pane);

    let mut codexes = Vec::new();
    for pane in [1, 2] {
        let (codex, at) = open(pane);
        let shown = attempt(40, || session(pane).is_some());
        println!("-- pane {pane} is an agent {:.2} s after Codex was opened: {shown}", at.elapsed().as_secs_f32());
        assert!(shown, "{}\n{:?}", codex.text(), desk.lock().unwrap().log);
        assert_eq!((view(pane).status, view(pane).items), (AgentStatus::Ready, Vec::new()), "nothing was said yet, and that can be shown");
        codexes.push(codex);
    }
    assert_ne!(session(1), session(2));

    let quiet = std::env::var_os("NYX_LIVE_QUIET").is_some();
    // The one that was opened last is asked first.
    for pane in if quiet { vec![] } else { vec![2, 1] } {
        let (had, other) = (desk.lock().unwrap().log.len(), 3 - pane);
        let codex = &codexes[pane as usize - 1];
        codex.pty.write(&b"Reply with the word ok."[..]).unwrap();
        std::thread::sleep(Duration::from_millis(500));
        codex.pty.write(&b"\r"[..]).unwrap();
        let done = attempt(90, || status(pane) == AgentStatus::Finished);
        assert!(done, "{}\n{:?}", codex.text(), desk.lock().unwrap().log);
        wait("the answer is read", 5, || view(pane).items.iter().any(|item| matches!(item, AgentItem::Message { .. })));
        assert!(matches!(view(pane).items[0], AgentItem::Prompt { .. }));
        println!("-- pane {pane}: a phone gets {} items, {:?}", view(pane).items.len(), view(pane).status);
        let log = desk.lock().unwrap().log[had..].to_vec();
        for hook in ["SessionStart", "PromptSubmitted", "TurnEnded"] {
            assert!(log.iter().any(|line| line.starts_with(&format!("pane {pane}: hook {hook}")) && line.contains("transcript: true")), "{hook}: {log:#?}");
        }
        assert!(!log.iter().any(|line| line.starts_with(&format!("pane {other}: hook"))), "{log:#?}");
    }

    codexes[1].pty.write(&b"/quit"[..]).unwrap();
    std::thread::sleep(Duration::from_millis(500));
    codexes[1].pty.write(&b"\r"[..]).unwrap();
    let foreground = || codexes[1].pty.shell_in_foreground();
    wait("Codex ends", 20, foreground);
    let at = Instant::now();
    wait("the pane is no agent", 10, || matches!(status(2), AgentStatus::Stopped { .. }));
    println!("-- pane 2 is no agent {:.2} s after Codex was gone", at.elapsed().as_secs_f32());
    assert_eq!(status(1), if quiet { AgentStatus::Ready } else { AgentStatus::Finished });
    let had = desk.lock().unwrap().log.len();
    // Its `SessionEnd` comes within this time, and is told to nobody.
    std::thread::sleep(Duration::from_secs(80));
    let log = desk.lock().unwrap().log[had..].to_vec();
    assert!(!log.iter().any(|line| line.starts_with("pane 2") || line.contains("hook")), "{log:#?}");

    for codex in codexes {
        codex.pty.close(Duration::from_secs(5));
    }
    drop(server);
    let _ = std::fs::remove_dir_all(dir);
}

fn attempt(secs: u64, holds: impl Fn() -> bool) -> bool {
    let end = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < end {
        if holds() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    holds()
}

fn wait(what: &str, secs: u64, holds: impl Fn() -> bool) {
    assert!(attempt(secs, holds), "{what}: not within {secs} s");
}
