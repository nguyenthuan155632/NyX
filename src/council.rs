//! Councils: two to five coding agents that think about one objective, decide with the
//! person, and build it. The rules are all in the crate `nyx-council`, which has no I/O.
//! Here is what stands around them on this Mac: the files, who speaks, and how an agent is
//! told that there is news. `design/council/` has the whole of it.
//!
//! [`Councils`] is owned by the event loop and never waits: a thread of its own writes
//! (`writer`), and comes back with an [`Event`]. It knows no window. What it has to know of
//! the panes it asks a [`World`], and what has to be done to them it leaves in
//! [`Councils::take_out`]. Without `council.preview` none of it is made.
//!
//! Nothing here can write to a terminal, and nothing that an agent sends leads to an act of
//! the person.

mod begin;
pub mod bell;
pub mod binding;
mod desk;
pub mod disk;
mod export;
mod fence;
mod held;
mod hooks;
mod log;
mod notice;
mod person;
mod reads;
mod ring;
mod serve;
mod store;
pub mod which;
mod world;
pub mod writer;

use std::collections::{BTreeMap, BTreeSet};
use std::hash::{BuildHasher, Hasher, RandomState};
use std::path::PathBuf;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Instant;

use nyx_council::{AgentKind, Body, BranchId, Code, CouncilId, Do, Effect, Reader, Refusal};
use serde_json::Value;

use crate::instance::agent::Process;
use crate::instance::council::{Ask, Line, Way};
use bell::Ringer;
use desk::{Bell, Desk, Key};
use held::{Held, Landed, Place, Then};
pub use begin::Offers;
pub use hooks::Hook;
#[cfg_attr(test, allow(unused_imports))]
pub use ring::Say;
use store::{Entry, Opened};
pub use world::{Does, Now, Sits, World};
use writer::{Done, Job, Writer};

/// What comes to the event loop.
pub enum Event {
    Asked(Box<Ask>, Line),
    /// The client of a line that was held is gone.
    Left(u64),
    Done(Done),
    /// If the Codex of this process knows `codex queue`.
    Version(Process, bool),
    Queued { council: CouncilId, key: Key, sentence: String, went: bool },
}

/// What has to be done to the panes.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Out {
    /// Start this agent in a pane of its own, with the sentence as its first prompt, and
    /// say with [`Councils::started`] where. `twin`: another seat has the same program.
    Start { council: CouncilId, key: Key, agent: AgentKind, folder: PathBuf, sentence: String, twin: bool },
}

pub type Tell = Arc<dyn Fn(Event) + Send + Sync>;
type MakeWriter = Box<dyn Fn(Box<dyn Fn(Done) + Send>) -> std::io::Result<Writer>>;

/// The panes with a seat, for the thread that takes requests: a hook in one of them is
/// answered by the event loop, and all others go on at once as ever.
#[derive(Clone, Default)]
pub struct Seated(Arc<Mutex<BTreeSet<u64>>>);

impl Seated {
    pub fn has(&self, pane: u64) -> bool {
        self.0.lock().is_ok_and(|panes| panes.contains(&pane))
    }

    fn set(&self, panes: BTreeSet<u64>) {
        if let Ok(mut now) = self.0.lock() {
            *now = panes;
        }
    }
}

enum Index {
    Unread,
    Asked,
    Read(Vec<Entry>),
}

/// An answer that waits for a text from the disk.
struct Fetch {
    ticket: u64,
    council: CouncilId,
    branch: BranchId,
    reader: Reader,
    value: Value,
    line: Line,
}

pub struct Councils {
    /// The process of this NyX.
    own: u32,
    root: PathBuf,
    tell: Tell,
    ringer: Arc<dyn Ringer>,
    make: MakeWriter,
    /// Started with the first thing that it has to do.
    writer: Option<Writer>,
    open: BTreeMap<CouncilId, Held>,
    index: Index,
    /// What all of them take on the disk, as last counted.
    size: u64,
    /// Requests that wait for the index, or for a Council that is being read.
    later: Vec<(Option<CouncilId>, Box<Ask>, Line)>,
    fetches: Vec<Fetch>,
    tickets: u64,
    versions: Vec<(Process, bool)>,
    asked_version: Vec<Process>,
    seated: Seated,
    out: Vec<Out>,
    offers: Offers,
}

/// Answers a request where Councils are off. Nothing is made for it.
pub fn off(way: Way, line: Line) {
    line.answer(&match way {
        // The hook of an agent: nothing to wait for, and nothing to say.
        Way::Wake => ring::over(),
        _ => Refusal::new(Code::WrongUse, "Councils are off. They are on with `preview = true` under `[council]` in ~/.config/nyx/config.toml, and a restart of NyX.").json(),
    });
}

/// A number that nobody can guess: a hash under keys that the system drew for this run.
fn random() -> u64 {
    static NEXT: AtomicU64 = AtomicU64::new(0);
    static KEYS: std::sync::OnceLock<RandomState> = std::sync::OnceLock::new();
    let mut hasher = KEYS.get_or_init(RandomState::new).build_hasher();
    hasher.write_u64(NEXT.fetch_add(1, Ordering::Relaxed));
    hasher.finish()
}

impl Councils {
    /// `root` is the folder of all Councils. Nothing is made or read yet.
    pub fn new(root: PathBuf, seated: Seated, ringer: Arc<dyn Ringer>, tell: Tell) -> Self {
        let folder = root.clone();
        Self::with(root, seated, ringer, tell, Box::new(move |done| Writer::start(folder.clone(), Box::new(disk::Real), done)))
    }

    fn with(root: PathBuf, seated: Seated, ringer: Arc<dyn Ringer>, tell: Tell, make: MakeWriter) -> Self {
        Self {
            own: std::process::id(),
            root,
            tell,
            ringer,
            make,
            writer: None,
            open: BTreeMap::new(),
            index: Index::Unread,
            size: 0,
            later: Vec::new(),
            fetches: Vec::new(),
            tickets: 0,
            versions: Vec::new(),
            asked_version: Vec::new(),
            seated,
            out: Vec::new(),
            offers: Offers::default(),
        }
    }

    /// What a start has where the person says nothing else, as the settings have it.
    pub fn offer(&mut self, offers: Offers) {
        self.offers = offers;
    }

    pub fn take_out(&mut self) -> Vec<Out> {
        std::mem::take(&mut self.out)
    }

    pub fn hear(&mut self, event: Event, now: Now, world: &dyn World) {
        match event {
            Event::Asked(ask, line) => self.asked(ask, line, now, world),
            Event::Left(id) => {
                let desks = self.open.values_mut().flat_map(|held| held.desks.values_mut());
                let left = desks.filter_map(|desk| {
                    let left = desk.waits.take_if(|waits| waits.line.id == id).is_some() | desk.hook.take_if(|line| line.id == id).is_some();
                    desk.pane.filter(|_| left)
                });
                // The hook that waits ends with its agent.
                let panes: Vec<u64> = left.collect();
                panes.into_iter().for_each(|pane| self.changed(pane, now, world));
            }
            Event::Done(done) => self.done(done, now, world),
            Event::Version(codex, can) => self.version(codex, can, now, world),
            Event::Queued { council, key, sentence, went } => self.queued(&council, &key, sentence, went, now),
        }
        self.reseat();
    }

    fn asked(&mut self, ask: Box<Ask>, line: Line, now: Now, world: &dyn World) {
        match ask.way {
            Way::Command | Way::Tool => self.said(ask, line, now, world),
            Way::Wake => self.wakes(&ask, line, now, world),
            // Which one is meant, and how much room there is, is in the index.
            Way::Person if !self.index_is_read() => self.later(ask, line),
            Way::Person => self.ordered(ask, line, now, world),
        }
    }

    fn done(&mut self, done: Done, now: Now, world: &dyn World) {
        match done {
            Done::Looked { all, size } => {
                // Those that began meanwhile are not in it yet.
                self.size = size;
                let new = self.open.iter().filter(|(id, _)| !all.iter().any(|entry| entry.id == **id)).filter_map(|(_, held)| held.entry());
                self.index = Index::Read(new.chain(all.iter().cloned()).collect());
                for (_, ask, line) in std::mem::take(&mut self.later) {
                    self.asked(ask, line, now, world);
                }
            }
            Done::Opened(id, opened) => self.opened(&id, opened, now, world),
            Done::Saved { id, ticket, size } => {
                let Some(held) = self.open.get_mut(&id) else { return };
                let before = held.size;
                let landed = held.written(ticket, size);
                self.size += held.size.saturating_sub(before);
                if held.stuck && held.now.seq == 0 {
                    // It never began.
                    self.open.remove(&id);
                    return;
                }
                self.land(&id, landed, now, world);
                self.save_index(&id, now);
            }
            Done::Thing { ticket, text } => self.fetched(ticket, text),
        }
    }

    fn opened(&mut self, id: &CouncilId, opened: Result<Box<Opened>, String>, now: Now, world: &dyn World) {
        let (mine, others) = std::mem::take(&mut self.later).into_iter().partition(|(of, ..)| of.as_ref() == Some(id));
        self.later = others;
        let mine: Vec<(Option<CouncilId>, Box<Ask>, Line)> = mine;
        match opened {
            Ok(opened) => {
                let folder = self.index().iter().find(|entry| entry.id == *id).map(|entry| entry.folder.clone()).unwrap_or_default();
                let mut held = Held::of(opened.council, folder);
                (held.read_only, held.missing, held.size) = (opened.read_only, opened.missing, opened.size);
                let goes_on = held.read_only.is_none() && !held.now.closed;
                self.open.insert(id.clone(), held);
                if goes_on {
                    // Programs do not outlive NyX, and nothing goes on by itself.
                    self.nyx(id, &(BranchId::main(), nyx_council::SeatId::A), Do::Interrupt, Then::default(), now, world);
                }
                mine.into_iter().for_each(|(_, ask, line)| self.asked(ask, line, now, world));
            }
            Err(why) => {
                eprintln!("nyx: a Council could not be read: {why}");
                let refusal = Refusal::new(Code::Unknown, "This Council could not be read from the disk.").json();
                mine.into_iter().for_each(|(_, _, line)| line.answer(&refusal));
            }
        }
    }

    /// Puts an act in line, and does at once what has nothing to wait for.
    fn submit(&mut self, id: &CouncilId, reply: nyx_council::wire::Reply, then: Then, now: Now, world: &dyn World) {
        let ticket = self.ticket();
        let Some(held) = self.open.get_mut(id) else { return };
        let job = held.submit(reply, then, ticket, now.at);
        let landed = held.at_once();
        if let Some(job) = job
            && !self.write(job)
        {
            self.done(Done::Saved { id: id.clone(), ticket, size: Err("the thread that writes is gone".into()) }, now, world);
        }
        self.land(id, landed, now, world);
    }

    /// Does what follows from acts that are on the disk now.
    fn land(&mut self, id: &CouncilId, landed: Vec<Landed>, now: Now, world: &dyn World) {
        for Landed { events, then } in landed {
            let Some(held) = self.open.get_mut(id) else { return };
            for event in &events {
                match &event.body {
                    Body::Left { seat } | Body::Lost { seat, .. } | Body::Replaced { seat, .. } => {
                        let key = held.root(&event.branch, *seat);
                        if key.0 == event.branch
                            && let Some(desk) = held.desks.get_mut(&key)
                        {
                            desk.leave();
                        }
                    }
                    Body::Closed {} => held.desks.values_mut().for_each(Desk::leave),
                    _ => {}
                }
            }
            let Then { binds, places, fetched, answer, again, ring } = then;
            if let Some((key, binding)) = binds {
                let desk = held.desks.entry(key).or_default();
                desk.pane = Some(binding.pane);
                desk.binding = Some(binding);
            }
            for (key, place) in places {
                let desk = held.desks.entry(key).or_default();
                desk.leave();
                (desk.pane, desk.new) = match place {
                    Place::Pane(pane) => (Some(pane), false),
                    Place::New => (None, true),
                };
            }
            if let Some(desk) = fetched.and_then(|key| held.desks.get_mut(&key)) {
                desk.fetched();
            }
            if let Some(answer) = answer {
                if let Some((op, digest)) = answer.keep {
                    held.answers.keep(&op, digest, answer.value.clone());
                }
                answer.lines.into_iter().for_each(|line| line.answer(&answer.value));
            }
            let wants = if events.is_empty() { Vec::new() } else { held.now.wants(&events) };
            let state = held.state(held.now.closed);
            if let Some(job) = state {
                self.write(job);
            }
            if let Some(ring) = ring {
                self.rings(id, ring, now);
            }
            if let Some((ask, line)) = again {
                self.asked(ask, line, now, world);
            }
            for want in wants {
                match want.what {
                    Effect::Tell { seat, notice, wake } => {
                        let Some(key) = self.open.get(id).map(|held| held.root(&want.branch, seat)) else { return };
                        self.told(id, &key, notice, wake, now, world);
                    }
                    Effect::StopWaking => {
                        let desks = self.open.get_mut(id).into_iter().flat_map(|held| held.desks.values_mut());
                        desks.for_each(Desk::stop_hook);
                    }
                    // For the window, the worktrees and Git, which come after this.
                    Effect::Open(_) | Effect::Hold(_) | Effect::AskPerson(_) | Effect::StartReview { .. } | Effect::Join | Effect::Land { .. } => {}
                }
            }
        }
    }

    /// Does what is due by now. When to look again.
    pub fn due(&mut self, now: Now, world: &dyn World) -> Option<Instant> {
        if self.open.is_empty() {
            return None;
        }
        let over = |until: Option<Instant>| until.is_some_and(|until| until <= now.at);
        for (id, key) in self.desks(|desk| over(desk.due_at())) {
            let Some(desk) = self.open.get_mut(&id).and_then(|held| held.desks.get_mut(&key)) else { continue };
            if matches!(desk.bell, Bell::Queued(until) if until <= now.at) {
                let does = desk.pane.and_then(|pane| world.sits(pane)).map(|sits| sits.does);
                Self::queue_is_over(desk, does);
            }
            let again = over(desk.again);
            if let Some(waits) = desk.waits.take_if(|waits| waits.until <= now.at) {
                self.serve(&id, &key, waits.ask, waits.line, now, world);
            }
            if again {
                self.ring(&id, &key, now, world);
            }
        }
        let pending = self.open.values_mut().filter_map(|held| held.pending(now.at)).min();
        let desks = self.open.values().flat_map(|held| held.desks.values()).filter_map(Desk::due_at).min();
        [pending, desks].into_iter().flatten().min()
    }

    /// The status line of a Codex said which session it shows, or something else of the
    /// agent in `pane` is different.
    pub fn changed(&mut self, pane: u64, now: Now, world: &dyn World) {
        for (id, key) in self.desks(|desk| desk.pane == Some(pane)) {
            let gone = self.open.get(&id).and_then(|held| held.desks.get(&key)?.binding.as_ref().map(binding::Binding::is_gone));
            match gone {
                Some(true) => self.nyx(&id, &key, Do::Lost { seat: key.1, why: "its program ended".into() }, Then::default(), now, world),
                _ if self.open.get(&id).and_then(|held| held.desks.get(&key)).is_some_and(|desk| desk.unseen.is_some()) => self.ring(&id, &key, now, world),
                _ => {}
            }
        }
        self.reseat();
    }

    /// A pane was closed, and what ran in it ends.
    pub fn closed(&mut self, pane: u64, now: Now, world: &dyn World) {
        for (id, key) in self.desks(|desk| desk.pane == Some(pane)) {
            let Some(desk) = self.open.get_mut(&id).and_then(|held| held.desks.get_mut(&key)) else { continue };
            desk.pane = None;
            if desk.binding.is_some() {
                self.nyx(&id, &key, Do::Lost { seat: key.1, why: "its pane was closed".into() }, Then::default(), now, world);
            }
        }
        self.reseat();
    }

    // What the others share.

    fn desks(&self, is: impl Fn(&Desk) -> bool) -> Vec<(CouncilId, Key)> {
        let all = self.open.iter().flat_map(|(id, held)| held.desks.iter().map(move |(key, desk)| (id, key, desk)));
        all.filter(|(_, _, desk)| is(desk)).map(|(id, key, _)| (id.clone(), key.clone())).collect()
    }

    fn reseat(&self) {
        let seats = self.open.values().flat_map(|held| held.desks.values()).filter(|desk| desk.binding.is_some());
        self.seated.set(seats.filter_map(|desk| desk.pane).collect());
    }

    fn ticket(&mut self) -> u64 {
        self.tickets += 1;
        self.tickets
    }

    /// Hands `job` to the thread that writes, which is started for the first one.
    fn write(&mut self, job: Job) -> bool {
        if self.writer.is_none() {
            let tell = Arc::clone(&self.tell);
            self.writer = (self.make)(Box::new(move |done| tell(Event::Done(done)))).inspect_err(|err| eprintln!("nyx: Councils cannot be written: {err}")).ok();
        }
        self.writer.as_ref().is_some_and(|writer| writer.send(job))
    }

    /// How a Council stands, for a test.
    #[cfg(test)]
    fn now(&self, id: &CouncilId) -> &nyx_council::Council {
        &self.open[id].now
    }
}

#[cfg(test)]
mod tests;
