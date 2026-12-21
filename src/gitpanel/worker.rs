//! Running nyx-git off the main thread for the Git panel. Every call into
//! the repository blocks (it runs `git`), so a screen never makes one: it
//! describes it as a `Job` and the panel's `Hub` runs it on a thread of its
//! own; the answer comes back to the main thread as a `Done` (the thread
//! wakes the event loop, which calls `Panel::poll`).
//!
//! A job names its *lane*, the resource it uses ("index" for the status and
//! what changes the index, "remote" for fetch, pull and push, "diff" for
//! diffs, any other name a screen picks). Jobs of one lane run one at a
//! time, in the order asked; jobs of different lanes run side by side. A
//! *coalesced* job (a refresh, the diff of the file now shown) replaces one
//! of the same lane and tag still waiting, and an answer to an older request
//! of it than the last one asked is dropped.
//!
//! Every job is stamped with the place it is for (the repository's root, or
//! the directory to start one in) and a generation that changes with the
//! place: answers for a place the panel left are dropped, whatever lane.
//!
//! What a job returns is its own type, boxed; the screen that asked takes
//! it back with `Done::take`:
//!
//! ```ignore
//! // In a Screen method, with the panel's `ctx`:
//! ctx.run(Job::on_repo(DIFF, "commit_diff", move |repo| repo.commit_diff(&sha, DiffLimits::default())).coalesced());
//! // Later, in the same screen's `done`:
//! fn done(&mut self, done: Done, ctx: &Ctx) -> Reply {
//!     if done.tag == "commit_diff" {
//!         match done.take::<nyx_git::Diff>() { Ok(diff) => …, Err(e) => … }
//!     }
//!     Reply::Handled
//! }
//! ```

use std::any::Any;
use std::collections::{HashMap, VecDeque};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};

use nyx_git::{Error, Repo};

use super::Section;

/// The lane of the status and of everything that changes the index or the
/// working tree (stage, unstage, commit, init): one at a time, so a status
/// read after a change sees it.
pub const INDEX: &str = "index";
/// The lane of fetch, pull and push.
pub const REMOTE: &str = "remote";
/// The lane of diffs being shown.
pub const DIFF: &str = "diff";
/// Reads that wait on nothing else (what a force push would lose).
pub const READ: &str = "read";
/// What is kept on disk of the repository's own reads (its status,
/// branches, log): read and written beside git, never behind it.
pub const CACHE: &str = "cache";

/// What a job returns, boxed; `Done::take` unboxes it.
pub type Payload = Box<dyn Any + Send>;

/// Who gets the answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum To {
    /// The panel itself (the status every screen shares).
    Panel,
    /// The screen of a section.
    Screen(Section),
}

/// Where a job runs: the place it was asked for, and the repository there
/// opened once and shared by the jobs of the same place.
pub struct At {
    place: PathBuf,
    repo: Arc<Mutex<Option<Repo>>>,
}

impl At {
    /// The repository's root, or the directory a repository is started in.
    pub fn place(&self) -> &Path {
        &self.place
    }

    /// The repository at the place, opened at the first ask.
    pub fn repo(&self) -> Result<Repo, Error> {
        let mut slot = self.repo.lock().unwrap_or_else(|e| e.into_inner());
        if let Some(r) = slot.as_ref() {
            return Ok(r.clone());
        }
        let r = Repo::open(&self.place)?;
        *slot = Some(r.clone());
        Ok(r)
    }
}

type Run = Box<dyn FnOnce(&At) -> Result<Payload, Error> + Send>;

/// One call to make off the main thread.
pub struct Job {
    pub lane: &'static str,
    /// What it is, for the one who gets the answer ("status", "push").
    pub tag: &'static str,
    /// It replaces a waiting job of the same lane and tag, and older
    /// answers of it are dropped.
    pub coalesce: bool,
    /// It changes the repository: the status is read again after it.
    pub changes: bool,
    run: Run,
}

impl std::fmt::Debug for Job {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Job").field("lane", &self.lane).field("tag", &self.tag).field("coalesce", &self.coalesce).field("changes", &self.changes).finish()
    }
}

impl Job {
    /// A job given the place (for what needs no repository yet, as `git
    /// init`).
    pub fn new<T: Any + Send>(lane: &'static str, tag: &'static str, run: impl FnOnce(&At) -> Result<T, Error> + Send + 'static) -> Job {
        Job { lane, tag, coalesce: false, changes: false, run: Box::new(move |at| run(at).map(|v| Box::new(v) as Payload)) }
    }

    /// A job on the repository at the place.
    pub fn on_repo<T: Any + Send>(lane: &'static str, tag: &'static str, run: impl FnOnce(&Repo) -> Result<T, Error> + Send + 'static) -> Job {
        Job::new(lane, tag, move |at| run(&at.repo()?))
    }

    pub fn coalesced(self) -> Job {
        Job { coalesce: true, ..self }
    }

    pub fn changing(self) -> Job {
        Job { changes: true, ..self }
    }
}

/// When and for what a job was asked.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stamp {
    pub generation: u64,
    pub seq: u64,
}

/// A job ready to run: what `Spawn` gets.
pub struct Task {
    pub at: At,
    pub stamp: Stamp,
    pub to: To,
    job: Job,
}

impl Task {
    #[cfg(test)]
    pub fn lane(&self) -> &'static str {
        self.job.lane
    }

    #[cfg(test)]
    pub fn tag(&self) -> &'static str {
        self.job.tag
    }

    /// Make the call (blocking) and say how it went.
    pub fn run(self) -> Done {
        let Task { at, stamp, to, job } = self;
        let (lane, tag, coalesce, changes) = (job.lane, job.tag, job.coalesce, job.changes);
        // A panic in git's output parsing must not take the panel's answer
        // with it: the lane would wait for ever.
        let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| (job.run)(&at)))
            .unwrap_or_else(|_| Err(Error::Other("Reading the repository failed unexpectedly".into())));
        Done { to, lane, tag, coalesce, changes, stamp, result }
    }

    /// The answer of a task that could not be started.
    pub fn failed(self, why: Error) -> Done {
        let Task { stamp, to, job, .. } = self;
        Done { to, lane: job.lane, tag: job.tag, coalesce: job.coalesce, changes: job.changes, stamp, result: Err(why) }
    }
}

/// The answer to a job, on the main thread.
pub struct Done {
    pub to: To,
    pub lane: &'static str,
    pub tag: &'static str,
    pub coalesce: bool,
    pub changes: bool,
    pub stamp: Stamp,
    pub result: Result<Payload, Error>,
}

impl std::fmt::Debug for Done {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Done").field("to", &self.to).field("lane", &self.lane).field("tag", &self.tag).field("stamp", &self.stamp).field("ok", &self.result.is_ok()).finish()
    }
}

impl Done {
    /// What the job returned, as the type it returned.
    pub fn take<T: Any>(self) -> Result<T, Error> {
        match self.result {
            Ok(v) => v.downcast::<T>().map(|b| *b).map_err(|_| Error::Other(format!("“{}” answered with another type", self.tag))),
            Err(e) => Err(e),
        }
    }

    /// The error, if it failed (without taking the answer).
    #[cfg(test)]
    pub fn error(&self) -> Option<&Error> {
        self.result.as_ref().err()
    }
}

/// How tasks are run: on threads in the app, by hand in tests.
pub trait Spawn {
    fn spawn(&self, task: Task);
}

/// A thread per task; the answer goes into a channel and `wake` tells the
/// event loop to call `Panel::poll`.
pub struct Threads {
    tx: Sender<Done>,
    wake: Arc<dyn Fn() + Send + Sync>,
}

impl Spawn for Threads {
    fn spawn(&self, task: Task) {
        // The task goes to the thread through a slot, so it can be had back
        // when no thread starts.
        let slot = Arc::new(Mutex::new(Some(task)));
        let (tx, wake, theirs) = (self.tx.clone(), Arc::clone(&self.wake), Arc::clone(&slot));
        let started = std::thread::Builder::new().name("nyx-git-panel".into()).spawn(move || {
            let task = theirs.lock().unwrap_or_else(|e| e.into_inner()).take();
            if let Some(task) = task {
                let _ = tx.send(task.run());
                wake();
            }
        });
        if let Err(err) = started
            && let Some(task) = slot.lock().unwrap_or_else(|e| e.into_inner()).take()
        {
            let _ = self.tx.send(task.failed(Error::Other(format!("Could not start a thread: {err}"))));
            (self.wake)();
        }
    }
}

/// Tasks kept until a test runs them (`Manual::run_all`).
#[cfg(test)]
#[derive(Clone, Default)]
pub struct Manual {
    pub tasks: Arc<Mutex<Vec<Task>>>,
}

#[cfg(test)]
impl Spawn for Manual {
    fn spawn(&self, task: Task) {
        self.tasks.lock().unwrap_or_else(|e| e.into_inner()).push(task);
    }
}

#[cfg(test)]
impl Manual {
    /// The tasks waiting, taken: `(lane, tag)` of each.
    pub fn waiting(&self) -> Vec<(&'static str, &'static str)> {
        self.tasks.lock().unwrap().iter().map(|t| (t.lane(), t.tag())).collect()
    }

    /// Run every task waiting, in order, and return their answers.
    pub fn run_all(&self) -> Vec<Done> {
        let tasks: Vec<Task> = std::mem::take(&mut *self.tasks.lock().unwrap());
        tasks.into_iter().map(Task::run).collect()
    }
}

#[derive(Default)]
struct Lane {
    /// The task running: its sequence number and tag.
    running: Option<(u64, &'static str)>,
    queue: VecDeque<(Job, To, u64)>,
}

/// The jobs of the panel of one window, on the main thread.
pub struct Hub {
    place: Option<PathBuf>,
    generation: u64,
    seq: u64,
    lanes: HashMap<&'static str, Lane>,
    /// The last sequence number asked of each coalesced (lane, tag).
    latest: HashMap<(&'static str, &'static str), u64>,
    repo: Arc<Mutex<Option<Repo>>>,
    spawn: Box<dyn Spawn>,
    answers: Option<Receiver<Done>>,
}

impl Hub {
    /// Jobs run on threads; `wake` is called from them when an answer is
    /// ready for `poll`.
    pub fn threads(wake: impl Fn() + Send + Sync + 'static) -> Hub {
        let (tx, rx) = mpsc::channel();
        Hub::with(Box::new(Threads { tx, wake: Arc::new(wake) }), Some(rx))
    }

    /// Jobs wait in `Manual` until run by hand; answers are given to
    /// `receive`.
    #[cfg(test)]
    pub fn manual() -> (Hub, Manual) {
        let m = Manual::default();
        (Hub::with(Box::new(m.clone()), None), m)
    }

    fn with(spawn: Box<dyn Spawn>, answers: Option<Receiver<Done>>) -> Hub {
        Hub { place: None, generation: 0, seq: 0, lanes: HashMap::new(), latest: HashMap::new(), repo: Arc::default(), spawn, answers }
    }

    #[cfg(test)]
    pub fn generation(&self) -> u64 {
        self.generation
    }

    /// Work at `place` from now on; true when it is another place. Jobs
    /// still out for the old one are forgotten, and so are their answers.
    pub fn set_place(&mut self, place: Option<PathBuf>) -> bool {
        if self.place == place {
            return false;
        }
        self.place = place;
        self.generation += 1;
        self.lanes.clear();
        self.latest.clear();
        self.repo = Arc::default();
        true
    }

    /// Ask for `job`, answered to `to`. Without a place it is dropped
    /// (false).
    pub fn submit(&mut self, job: Job, to: To) -> bool {
        if self.place.is_none() {
            return false;
        }
        self.seq += 1;
        let seq = self.seq;
        let lane = self.lanes.entry(job.lane).or_default();
        if job.coalesce {
            self.latest.insert((job.lane, job.tag), seq);
            lane.queue.retain(|(j, _, _)| !(j.coalesce && j.tag == job.tag));
        }
        let name = job.lane;
        lane.queue.push_back((job, to, seq));
        self.start(name);
        true
    }

    /// Start the next job of `lane` if none runs.
    fn start(&mut self, name: &'static str) {
        let Some(place) = self.place.clone() else {
            return;
        };
        let Some(lane) = self.lanes.get_mut(name) else {
            return;
        };
        if lane.running.is_some() {
            return;
        }
        let Some((job, to, seq)) = lane.queue.pop_front() else {
            return;
        };
        lane.running = Some((seq, job.tag));
        let at = At { place, repo: Arc::clone(&self.repo) };
        self.spawn.spawn(Task { at, stamp: Stamp { generation: self.generation, seq }, to, job });
    }

    /// An answer came: the next job of its lane starts, and it is given
    /// back unless it is stale (another place, or an older request of a
    /// coalesced job than the last asked).
    pub fn receive(&mut self, done: Done) -> Option<Done> {
        if done.stamp.generation != self.generation {
            return None;
        }
        if let Some(lane) = self.lanes.get_mut(done.lane)
            && lane.running.is_some_and(|(seq, _)| seq == done.stamp.seq)
        {
            lane.running = None;
        }
        self.start(done.lane);
        if done.coalesce && self.latest.get(&(done.lane, done.tag)).is_some_and(|&last| last > done.stamp.seq) {
            return None;
        }
        Some(done)
    }

    /// The answers that came on threads, fresh ones only.
    pub fn poll(&mut self) -> Vec<Done> {
        let came: Vec<Done> = match &self.answers {
            Some(rx) => rx.try_iter().collect(),
            None => Vec::new(),
        };
        came.into_iter().filter_map(|d| self.receive(d)).collect()
    }

    /// The tag of the job running on `lane` (screens read it from
    /// `Shared::running`).
    #[cfg(test)]
    pub fn running(&self, lane: &str) -> Option<&'static str> {
        self.lanes.get(lane).and_then(|l| l.running.map(|(_, tag)| tag))
    }

    /// A job tagged `tag` runs or waits on `lane`.
    #[cfg(test)]
    pub fn pending(&self, lane: &str, tag: &str) -> bool {
        self.lanes.get(lane).is_some_and(|l| l.running.is_some_and(|(_, t)| t == tag) || l.queue.iter().any(|(j, _, _)| j.tag == tag))
    }

    /// What runs, by lane: `(lane, tag)`.
    pub fn busy(&self) -> Vec<(&'static str, &'static str)> {
        let mut v: Vec<_> = self.lanes.iter().filter_map(|(name, l)| l.running.map(|(_, tag)| (*name, tag))).collect();
        v.sort();
        v
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn job(lane: &'static str, tag: &'static str, n: u32) -> Job {
        Job::new(lane, tag, move |_| Ok(n))
    }

    fn hub() -> (Hub, Manual) {
        let (mut h, m) = Hub::manual();
        h.set_place(Some("/r".into()));
        (h, m)
    }

    #[test]
    fn nothing_runs_without_a_place() {
        let (mut h, m) = Hub::manual();
        assert!(!h.submit(job(INDEX, "status", 1), To::Panel));
        assert!(m.waiting().is_empty());
    }

    /// One job at a time per lane, in order; lanes run side by side.
    #[test]
    fn a_lane_runs_one_at_a_time() {
        let (mut h, m) = hub();
        h.submit(job(INDEX, "stage", 1), To::Panel);
        h.submit(job(INDEX, "commit", 2), To::Panel);
        h.submit(job(REMOTE, "push", 3), To::Panel);
        assert_eq!(m.waiting(), [(INDEX, "stage"), (REMOTE, "push")]);
        assert_eq!(h.running(INDEX), Some("stage"));
        assert!(h.pending(INDEX, "commit"));
        let done = m.run_all();
        let back: Vec<_> = done.into_iter().filter_map(|d| h.receive(d)).map(|d| (d.tag, d.take::<u32>().unwrap())).collect();
        assert_eq!(back, [("stage", 1), ("push", 3)]);
        // The commit started when the stage came back.
        assert_eq!(m.waiting(), [(INDEX, "commit")]);
        assert_eq!(h.running(REMOTE), None);
        let d = h.receive(m.run_all().pop().unwrap()).unwrap();
        assert_eq!(d.take::<u32>(), Ok(2));
        assert!(h.busy().is_empty());
    }

    /// Repeated refreshes become one waiting, and an older answer of a
    /// coalesced job is dropped.
    #[test]
    fn refreshes_coalesce() {
        let (mut h, m) = hub();
        h.submit(job(INDEX, "status", 1).coalesced(), To::Panel);
        h.submit(job(INDEX, "status", 2).coalesced(), To::Panel);
        h.submit(job(INDEX, "status", 3).coalesced(), To::Panel);
        // The first runs; the third replaced the second while waiting.
        let first = m.run_all().pop().unwrap();
        assert!(h.receive(first).is_none(), "an answer older than the last asked");
        let d = h.receive(m.run_all().pop().unwrap()).unwrap();
        assert_eq!(d.take::<u32>(), Ok(3));
        assert!(m.waiting().is_empty(), "the second never ran");
        // Plain jobs never replace each other.
        h.submit(job(INDEX, "stage", 1), To::Panel);
        h.submit(job(INDEX, "stage", 2), To::Panel);
        let a = h.receive(m.run_all().pop().unwrap()).unwrap();
        let b = h.receive(m.run_all().pop().unwrap()).unwrap();
        assert_eq!((a.take::<u32>(), b.take::<u32>()), (Ok(1), Ok(2)));
    }

    /// Answers for a place the panel left are dropped, and its lanes are
    /// free for the new place at once.
    #[test]
    fn another_place_drops_old_answers() {
        let (mut h, m) = hub();
        h.submit(job(REMOTE, "push", 1), To::Screen(Section::Overview));
        let old = m.run_all();
        assert!(h.set_place(Some("/other".into())));
        assert!(!h.set_place(Some("/other".into())), "the same place again");
        h.submit(job(REMOTE, "fetch", 2), To::Panel);
        assert_eq!(m.waiting(), [(REMOTE, "fetch")], "not held back by the old push");
        assert!(old.into_iter().all(|d| h.receive(d).is_none()));
        assert_eq!(h.running(REMOTE), Some("fetch"), "the old answer did not free the new lane");
        let d = h.receive(m.run_all().pop().unwrap()).unwrap();
        assert_eq!((d.to, d.stamp.generation), (To::Panel, h.generation()));
    }

    #[test]
    fn answers_carry_errors_and_types() {
        let (mut h, m) = hub();
        h.submit(Job::new(READ, "fail", |_| Err::<(), _>(Error::TimedOut)), To::Panel);
        h.submit(Job::new(DIFF, "text", |at| Ok(at.place().display().to_string())), To::Panel);
        let mut done: Vec<Done> = m.run_all().into_iter().filter_map(|d| h.receive(d)).collect();
        let text = done.pop().unwrap();
        assert_eq!(text.take::<String>(), Ok("/r".into()));
        let fail = done.pop().unwrap();
        assert_eq!(fail.error(), Some(&Error::TimedOut));
        h.submit(job(READ, "n", 1), To::Panel);
        let d = h.receive(m.run_all().pop().unwrap()).unwrap();
        assert!(matches!(d.take::<String>(), Err(Error::Other(_))), "asked as the wrong type");
    }

    /// A task that panics still answers, so its lane goes on.
    #[test]
    fn a_panic_is_an_error() {
        let (mut h, m) = hub();
        h.submit(Job::new(INDEX, "boom", |_| -> Result<(), Error> { panic!("parse") }), To::Panel);
        h.submit(job(INDEX, "next", 1), To::Panel);
        let prev = std::panic::take_hook();
        std::panic::set_hook(Box::new(|_| {}));
        let d = m.run_all().pop().unwrap();
        std::panic::set_hook(prev);
        assert!(h.receive(d).unwrap().error().is_some());
        assert_eq!(m.waiting(), [(INDEX, "next")]);
    }

    /// The real spawner answers through its channel and wakes the loop.
    #[test]
    fn threads_answer_and_wake() {
        let woke = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let w = Arc::clone(&woke);
        let mut h = Hub::threads(move || {
            w.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
        });
        h.set_place(Some("/r".into()));
        h.submit(job(READ, "n", 7), To::Panel);
        let mut got = Vec::new();
        // The thread's answer comes when it comes: wait on the channel, not
        // on a clock.
        while got.is_empty() {
            got = h.poll();
            if got.is_empty() {
                std::thread::yield_now();
            }
        }
        assert_eq!(got.pop().unwrap().take::<u32>(), Ok(7));
        // The wake follows the answer on the same thread.
        while woke.load(std::sync::atomic::Ordering::SeqCst) == 0 {
            std::thread::yield_now();
        }
        assert_eq!(woke.load(std::sync::atomic::Ordering::SeqCst), 1);
    }
}
