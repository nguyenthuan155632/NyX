//! The app: the same Councils and the same socket, and a list of panes in a file.

use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};

use nyx_council::{AgentKind, Millis};
use serde_json::{Value, json};

use crate::council::{Councils, Does, Event, Now, Seated, Sits, World};
use crate::instance::agent::Process;
use crate::instance::council::Call;
use crate::instance::{self, socket_path};
use crate::pilot::kinds::{AgentKind as Program, kind_of_process};

/// The variable that has this program serve as the app.
pub const SERVES: &str = "NYX_TEST_COUNCIL_APP";

/// A folder of a test, gone after it.
pub struct Top(pub PathBuf);

impl Top {
    pub fn new(name: &str) -> Self {
        // Short: the path of a socket has at most 104 bytes.
        let top = PathBuf::from(format!("/tmp/nyx-cn-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&top);
        std::fs::create_dir_all(top.join("home/.config/nyx")).unwrap();
        std::fs::write(top.join("home/.config/nyx/config.toml"), "[council]\npreview = true\n").unwrap();
        std::fs::create_dir(top.join("work")).unwrap();
        std::fs::create_dir(top.join("bin")).unwrap();
        for agent in ["claude", "codex"] {
            std::os::unix::fs::symlink("/bin/bash", top.join("bin").join(agent)).unwrap();
        }
        Self(top)
    }

    pub fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }

    /// Which process each pane has, and the session it shows.
    pub fn panes(&self, panes: &[(u64, u32, Option<&str>)]) {
        let all: Vec<Value> = panes.iter().map(|(pane, pid, session)| json!({ "pane": pane, "pid": pid, "session": session })).collect();
        std::fs::write(self.path("panes.new"), json!(all).to_string()).unwrap();
        std::fs::rename(self.path("panes.new"), self.path("panes.json")).unwrap();
    }
}

impl Drop for Top {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.0);
    }
}

/// The app that runs for a test.
pub struct Nyx {
    child: Child,
    pub socket: PathBuf,
}

impl Nyx {
    pub fn start(top: &Top) -> Self {
        Self::with(top, "on")
    }

    /// One without `council.preview`.
    pub fn start_off(top: &Top) -> Self {
        Self::with(top, "off")
    }

    fn with(top: &Top, preview: &str) -> Self {
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", "serves_as_the_app", "--ignored", "--nocapture"])
            .env(SERVES, &top.0)
            .env("NYX_TEST_COUNCIL_PREVIEW", preview)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .spawn()
            .unwrap();
        let socket = socket_path(&top.path("state"));
        let until = Instant::now() + Duration::from_secs(20);
        while std::fs::read_to_string(top.path("serves")).ok().as_deref() != Some(&child.id().to_string()) {
            assert!(Instant::now() < until, "the app did not start");
            std::thread::sleep(Duration::from_millis(10));
        }
        Self { child, socket }
    }

    pub fn pid(&self) -> u32 {
        self.child.id()
    }

    /// As a power cut: it gets no time for anything.
    pub fn kill_now(&mut self) {
        let _ = self.child.kill();
        let _ = self.child.wait();
    }

    pub fn kill(mut self) {
        self.kill_now();
    }
}

impl Drop for Nyx {
    fn drop(&mut self) {
        self.kill_now();
    }
}

struct Panes(PathBuf);

impl Panes {
    fn all(&self) -> Vec<Value> {
        let text = std::fs::read_to_string(self.0.join("panes.json")).unwrap_or_default();
        serde_json::from_str(&text).unwrap_or_default()
    }

    fn of(&self, pane: u64) -> Option<Value> {
        self.all().into_iter().find(|one| one["pane"] == pane)
    }
}

impl World for Panes {
    fn shell(&self, pane: u64) -> Option<u32> {
        self.of(pane)?["pid"].as_u64()?.try_into().ok()
    }

    fn sits(&self, pane: u64) -> Option<Sits> {
        let pid = i32::try_from(self.shell(pane)?).ok()?;
        let agent = match kind_of_process(pid)? {
            Program::Claude => AgentKind::Claude,
            Program::Codex => AgentKind::Codex,
        };
        let session = self.of(pane)?["session"].as_str().map(String::from);
        let shown: Option<Millis> = (agent == AgentKind::Codex).then(|| Now::new().millis);
        Some(Sits { agent, process: Process::of(pid), session, model: None, folder: Some(self.0.join("work")), does: Does::Rests, shown, began: None })
    }

    fn panes(&self) -> Vec<u64> {
        self.all().iter().filter_map(|one| one["pane"].as_u64()).collect()
    }

    fn title(&self, pane: u64) -> String {
        format!("tab {pane}")
    }

    fn folder(&self, _: u64) -> Option<PathBuf> {
        Some(self.0.join("work"))
    }

    fn typed(&self, _: u64) -> Option<Instant> {
        None
    }

    fn used_up(&self, _: AgentKind) -> bool {
        false
    }
}

/// Nobody is rung: no agent is called by a test.
struct NoBell;

impl crate::council::bell::Ringer for NoBell {
    fn version(&self, _: Process) -> Option<String> {
        None
    }

    fn queue(&self, _: Process, _: &str, _: &str) -> Result<(), String> {
        Err("there is no agent".into())
    }
}

/// Is the app, until it is killed: what `main` and `app::council` do with the events.
pub fn serve(top: &Path) {
    let lock = instance::lock(&top.join("state")).unwrap().expect("another one runs");
    let (tx, events) = mpsc::channel::<Event>();
    let (take, tell) = (tx.clone(), tx);
    let take = std::sync::Mutex::new(take);
    let take: instance::council::Take = Arc::new(move |call| {
        let event = match call {
            Call::Asked(ask, line) => Event::Asked(ask, line),
            Call::Left(id) => Event::Left(id),
        };
        take.lock().unwrap().send(event).is_ok()
    });
    let _server = lock.listen().unwrap().serve_with(|_| Err("only Councils here".into()), Some(take)).unwrap();
    std::fs::write(top.join("serves"), std::process::id().to_string()).unwrap();

    let on = std::env::var("NYX_TEST_COUNCIL_PREVIEW").as_deref() != Ok("off");
    let panes = Panes(top.to_path_buf());
    let tell = std::sync::Mutex::new(tell);
    let tell: crate::council::Tell = Arc::new(move |event| drop(tell.lock().unwrap().send(event)));
    let mut councils = Councils::new(top.join("state/councils"), Seated::default(), Arc::new(NoBell), tell);
    loop {
        let wait = councils.due(Now::new(), &panes).map_or(Duration::from_secs(3600), |at| at.saturating_duration_since(Instant::now()));
        match events.recv_timeout(wait) {
            Ok(Event::Asked(ask, line)) if !on => crate::council::off(ask.way, line),
            Ok(event) => councils.hear(event, Now::new(), &panes),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        }
        let out = councils.take_out();
        assert!(out.is_empty(), "no test starts an agent: {out:?}");
    }
}
