//! Two agents, the person and the files, without a window: what each says goes the whole
//! way through the coordinator and a real writer.

mod bells;
mod talk;

use std::process::{Child, Command, Stdio};
use std::sync::mpsc::{Receiver, channel};
use std::time::Duration;

use nyx_council::SeatId;
use serde_json::json;

use super::disk::{Disk, Real};
use super::store::tests::Folder;
use super::world::stand_in::Panes;
use super::*;
use crate::instance::agent::From;
use crate::instance::council::Said;
use crate::pilot::kinds::AgentKind as Program;

/// A program that runs until the test is over.
pub struct Runs(Child);

impl Runs {
    fn new() -> Self {
        Self(Command::new("/bin/sleep").arg("600").stdin(Stdio::null()).spawn().unwrap())
    }

    fn process(&self) -> Process {
        Process::of(self.0.id() as i32).unwrap()
    }

    fn end(&mut self) {
        let _ = self.0.kill();
        let _ = self.0.wait();
    }
}

impl Drop for Runs {
    fn drop(&mut self) {
        self.end();
    }
}

/// What `codex queue` was called with, and what it says.
#[derive(Default)]
pub struct Bells {
    rung: Mutex<Vec<(Process, String, String)>>,
    fails: std::sync::atomic::AtomicBool,
    old: std::sync::atomic::AtomicBool,
}

impl Ringer for Bells {
    fn version(&self, _: Process) -> Option<String> {
        Some(if self.old.load(Ordering::SeqCst) { "codex-cli 0.120.0" } else { "codex-cli 0.180.0" }.into())
    }

    fn queue(&self, codex: Process, thread: &str, sentence: &str) -> Result<(), String> {
        self.rung.lock().unwrap().push((codex, thread.into(), sentence.into()));
        if self.fails.load(Ordering::SeqCst) { Err("no".into()) } else { Ok(()) }
    }
}

pub type Answered = Box<dyn Fn() -> Option<Value>>;

/// A NyX with Claude Code in pane 7 and Codex in pane 8.
pub struct Desk2 {
    pub councils: Councils,
    pub events: Receiver<Event>,
    pub world: Panes,
    pub bells: Arc<Bells>,
    pub seated: Seated,
    pub claude: Runs,
    pub codex: Runs,
    pub server: Runs,
    pub now: Now,
}

const CLAUDE: u64 = 7;
const CODEX: u64 = 8;
const THREAD: &str = "01a2-thread";

impl Desk2 {
    pub fn new(folder: &Folder) -> Self {
        Self::on(folder, || Box::new(Real))
    }

    pub fn on(folder: &Folder, disk: impl Fn() -> Box<dyn Disk> + 'static) -> Self {
        let (tx, events) = channel();
        let (bells, seated) = (Arc::<Bells>::default(), Seated::default());
        let root = folder.0.clone();
        let tx = Mutex::new(tx);
        let tell: Tell = Arc::new(move |event| drop(tx.lock().unwrap().send(event)));
        let make: MakeWriter = Box::new(move |done| Writer::start(root.clone(), disk(), done));
        let councils = Councils::with(folder.0.clone(), seated.clone(), bells.clone(), tell, make);
        let (claude, codex, server) = (Runs::new(), Runs::new(), Runs::new());
        let now = Now::new();
        let mut world = Panes::default();
        world.shells.extend([(CLAUDE, 5), (CODEX, 6), (9, 4)]);
        let sits = |agent, process: &Runs, session: &str| Sits { agent, process: Some(process.process()), session: Some(session.into()), model: None, folder: Some("/w".into()), does: Does::Rests, shown: Some(now.millis), began: None };
        world.sits.insert(CLAUDE, sits(AgentKind::Claude, &claude, "s-claude"));
        world.sits.insert(CODEX, sits(AgentKind::Codex, &codex, THREAD));
        Self { councils, events, world, bells, seated, claude, codex, server, now }
    }

    fn ask(&self, way: Way, body: Value) -> Ask {
        let none = |pid| (pid, None);
        let (pane, line, thread) = match way {
            Way::Tool => (CODEX, vec![none(self.server.process().pid), (60, Some((Program::Codex, self.codex.process())))], Some(THREAD.into())),
            Way::Person => (9, vec![none(90), none(4)], None),
            Way::Command | Way::Wake => (CLAUDE, vec![none(91), (self.claude.process().pid, Some((Program::Claude, self.claude.process()))), none(5)], None),
        };
        let sender = Some(self.server.process()).filter(|_| way == Way::Tool);
        Ask { pane: Some((std::process::id(), pane)), way, said: Said { thread, ..Said::default() }, body, from: From { line, shows: Vec::new() }, sender }
    }

    /// Sends, and gives back where the answer will be.
    pub fn send(&mut self, way: Way, body: Value) -> Answered {
        let ask = self.ask(way, body);
        self.send_as(ask)
    }

    pub fn send_as(&mut self, ask: Ask) -> Answered {
        let (line, answer) = Line::of_test();
        self.councils.hear(Event::Asked(Box::new(ask), line), self.now, &self.world);
        Box::new(answer)
    }

    /// Takes in what comes from the threads until nothing more does.
    pub fn settle(&mut self) {
        while let Ok(event) = self.events.recv_timeout(Duration::from_millis(150)) {
            self.councils.hear(event, self.now, &self.world);
        }
    }

    pub fn says(&mut self, way: Way, body: Value) -> Value {
        let answer = self.send(way, body);
        let until = std::time::Instant::now() + Duration::from_secs(20);
        loop {
            if let Some(answer) = answer() {
                return answer;
            }
            assert!(std::time::Instant::now() < until, "no answer");
            if let Ok(event) = self.events.recv_timeout(Duration::from_millis(50)) {
                self.councils.hear(event, self.now, &self.world);
            }
        }
    }

    pub fn ok(&mut self, way: Way, body: Value) -> Value {
        let answer = self.says(way, body.clone());
        assert_eq!(answer["ok"], true, "{body} -> {answer}");
        answer
    }

    pub fn later(&mut self, seconds: f32) {
        let more = Duration::from_secs_f32(seconds);
        self.now = Now { at: self.now.at + more, millis: self.now.millis + more.as_millis() as u64 };
        self.councils.due(self.now, &self.world);
    }

    /// Begins one with both agents, and has them sit down.
    pub fn begins(&mut self, more: Value) -> CouncilId {
        let mut body = json!({ "do": "new", "op": "op_new1", "objective": "Which way to sync", "folder": "/", "seats": [{ "pane": CLAUDE }, { "pane": CODEX }] });
        body.as_object_mut().unwrap().extend(more.as_object().unwrap().clone());
        let began = self.ok(Way::Person, body);
        let code = |n: usize| began["seats"][n]["sentence"].as_str().unwrap().trim_end_matches('.').rsplit(' ').next().unwrap().to_string();
        self.ok(Way::Command, json!({ "verb": "join", "code": code(0), "op": "op_join_a" }));
        self.ok(Way::Tool, json!({ "verb": "join", "code": code(1), "op": "op_join_b" }));
        self.settle();
        CouncilId::from(began["council"].as_str().unwrap())
    }

    pub fn desk(&self, id: &CouncilId, seat: SeatId) -> &Desk {
        &self.councils.open[id].desks[&(BranchId::main(), seat)]
    }
}

pub fn proposal(summary: &str, op: &str) -> Value {
    json!({ "verb": "propose", "op": op, "summary": summary, "claims": [{ "kind": "solution", "text": format!("{summary} in order"), "why": "It is small" }] })
}
