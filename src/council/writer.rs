//! The thread that writes Councils to the disk, and reads them. Nothing else waits for
//! the disk, and never a frame.
//!
//! What `ok` means hangs on the order here: the texts of an act, each in a file under its
//! hash; then its lines in the log, and a sync; then the app is told, which only now
//! applies the events, answers and does what follows. Acts that come while the disk is
//! busy are taken together, so they share one sync. If one of a Council fails, all that
//! came after it do too: they were decided on a state that does not come to be.

use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::mpsc::{Receiver, Sender, channel};
use std::time::Duration;

use nyx_council::wire::Kept;
use nyx_council::{Council, CouncilId, Event, Hash};

use super::disk::Disk;
use super::store::{Entry, Opened, Store};

/// How long the first of several acts waits for those that come with it.
const TOGETHER: Duration = Duration::from_millis(1);
/// Most acts that share one sync.
const MANY: usize = 64;

pub enum Job {
    /// Read the list of all.
    Look,
    Open(CouncilId),
    /// An act, under the number by which its answer comes back. With `new` the folder is
    /// made first.
    Save { id: CouncilId, ticket: u64, new: bool, bodies: Vec<Kept>, events: Vec<Event> },
    /// The state after the event with this checksum, to open it quickly next time.
    State(Box<Council>, u32),
    Index(Vec<Entry>),
    /// The whole text of a piece of evidence.
    Thing { id: CouncilId, hash: Hash, ticket: u64 },
}

#[derive(Debug)]
pub enum Done {
    Looked { all: Vec<Entry>, size: u64 },
    Opened(CouncilId, Result<Box<Opened>, String>),
    /// On the disk, and how large the Council is now; or why not.
    Saved { id: CouncilId, ticket: u64, size: Result<u64, String> },
    Thing { ticket: u64, text: Option<String> },
}

/// Ends when it is dropped, after what it was given.
pub struct Writer(Sender<Job>);

impl Writer {
    pub fn start(root: PathBuf, disk: Box<dyn Disk>, tell: impl Fn(Done) + Send + 'static) -> std::io::Result<Self> {
        let (jobs, taken) = channel();
        std::thread::Builder::new().name("nyx-council".into()).spawn(move || run(&taken, Store::new(root, disk), &tell))?;
        Ok(Self(jobs))
    }

    /// False when the thread is gone.
    pub fn send(&self, job: Job) -> bool {
        self.0.send(job).is_ok()
    }
}

fn run(jobs: &Receiver<Job>, mut store: Store, tell: &dyn Fn(Done)) {
    while let Ok(first) = jobs.recv() {
        let mut all = vec![first];
        while all.len() < MANY
            && matches!(all.last(), Some(Job::Save { .. }))
            && let Ok(next) = jobs.try_recv().or_else(|_| jobs.recv_timeout(TOGETHER).map_err(drop))
        {
            all.push(next);
        }
        round(&mut store, all, tell);
    }
}

/// One act that is being written.
struct Act {
    ticket: u64,
    events: Vec<Event>,
    /// Its texts are not there, so it counts as failed, and so do those after it.
    failed: Option<String>,
}

fn round(store: &mut Store, jobs: Vec<Job>, tell: &dyn Fn(Done)) {
    let mut acts: BTreeMap<CouncilId, Vec<Act>> = BTreeMap::new();
    let mut others = Vec::new();
    for job in jobs {
        match job {
            Job::Save { id, ticket, new, bodies, events } => {
                let mine = acts.entry(id.clone()).or_default();
                let before = mine.last().and_then(|act| act.failed.clone());
                let failed = before.or_else(|| {
                    let begun = if new { store.begin(&id) } else { Ok(()) };
                    begun.and_then(|()| store.save_bodies(&id, &bodies)).err().map(|err| err.to_string())
                });
                mine.push(Act { ticket, events, failed });
            }
            other => others.push(other),
        }
    }
    for (id, acts) in acts {
        let good: Vec<&[Event]> = acts.iter().filter(|act| act.failed.is_none()).map(|act| act.events.as_slice()).collect();
        let saved = if good.is_empty() { Ok(0) } else { store.save_events(&id, &good).map_err(|err| err.to_string()) };
        if saved.is_err() {
            store.undo(&id);
        }
        for act in acts {
            let size = act.failed.map_or(saved.clone(), Err);
            tell(Done::Saved { id: id.clone(), ticket: act.ticket, size });
        }
    }
    for job in others {
        match job {
            Job::Look => tell(Done::Looked { all: store.index(), size: store.size() }),
            Job::Open(id) => {
                let opened = store.open(&id).map(Box::new).map_err(|err| err.to_string());
                tell(Done::Opened(id, opened));
            }
            // Both can be made anew from the log: nothing is lost when they fail.
            Job::State(council, sum) => drop(store.save_state(&council, sum)),
            Job::Index(all) => drop(store.save_index(&all)),
            Job::Thing { id, hash, ticket } => tell(Done::Thing { ticket, text: store.thing(&id, &hash) }),
            Job::Save { .. } => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use std::sync::mpsc::Receiver;
    use std::time::Duration;

    use super::super::disk::{Real, broken::*};
    use super::super::log;
    use super::super::log::tests::acts;
    use super::super::store::tests::Folder;
    use super::*;

    fn start(folder: &Folder, disk: impl Disk + 'static) -> (Writer, Receiver<Done>) {
        let (tx, rx) = channel();
        let writer = Writer::start(folder.0.clone(), Box::new(disk), move |done| drop(tx.send(done))).unwrap();
        (writer, rx)
    }

    fn save(id: &CouncilId, ticket: u64, events: &[Event]) -> Job {
        let bodies = vec![Kept::Evidence(hash(ticket), text(ticket))];
        Job::Save { id: id.clone(), ticket, new: ticket == 0, bodies, events: events.to_vec() }
    }

    fn text(ticket: u64) -> String {
        format!("what was shown in act {ticket}")
    }

    fn hash(ticket: u64) -> Hash {
        use sha2::{Digest, Sha256};
        Hash(Sha256::digest(text(ticket).as_bytes()).iter().map(|b| format!("{b:02x}")).collect())
    }

    /// The tickets that were said to be saved, until `n` were answered or none comes.
    fn saved(done: &Receiver<Done>, n: usize) -> Vec<(u64, bool)> {
        let soon = Duration::from_secs(10);
        (0..n)
            .map_while(|_| match done.recv_timeout(soon) {
                Ok(Done::Saved { ticket, size, .. }) => Some((ticket, size.is_ok())),
                _ => None,
            })
            .collect()
    }

    const ACTS: usize = 5;

    /// How many steps it takes to write all acts one after another.
    fn steps() -> usize {
        let folder = Folder::new("steps");
        let disk = Broken::new(How::Killed, usize::MAX);
        let steps = disk.steps.clone();
        let (writer, done) = start(&folder, disk);
        let acts = acts(ACTS);
        let id = Council::of(&acts.concat().into_iter().collect()).id.clone();
        for (i, act) in acts.iter().enumerate() {
            writer.send(save(&id, i as u64, act));
            assert_eq!(saved(&done, 1), [(i as u64, true)]);
        }
        steps.load(std::sync::atomic::Ordering::SeqCst)
    }

    #[test]
    fn killed_at_any_step_it_has_all_that_was_said_to_be_saved() {
        let acts = acts(ACTS);
        let id = Council::of(&acts.concat().into_iter().collect()).id.clone();
        for at in 0..steps() {
            let folder = Folder::new(&format!("killed-{at}"));
            let disk = Broken::new(How::Killed, at);
            let (writer, done) = start(&folder, disk.clone());
            let mut ok = 0;
            for (i, act) in acts.iter().enumerate() {
                writer.send(save(&id, i as u64, act));
                let (_, saved) = saved(&done, 1)[0];
                // What is said after the end is heard by nobody.
                if disk.is_dead() {
                    assert!(!saved, "step {at}: nothing is saved by a dead one");
                    break;
                }
                assert!(saved);
                ok = i + 1;
            }
            drop((writer, done));
            let Ok(opened) = folder.store().open(&id) else {
                assert_eq!(ok, 0, "step {at}: an act that had ok is lost");
                continue;
            };
            let there = opened.council.seq as usize;
            let least = acts[..ok].concat().len();
            let most = acts[..(ok + 1).min(ACTS)].concat().len();
            assert!(there == least || there == most, "step {at}: half of an act is there ({there}, {least}, {most})");
            assert_eq!(opened.read_only, None, "step {at}");
            // Every event names texts that are there.
            for act in 0..ok as u64 {
                assert_eq!(folder.store().thing(&id, &hash(act)), Some(text(act)), "step {at}");
            }
            // And it goes on from there.
            let mut store = folder.store();
            store.open(&id).unwrap();
            let next = if there == most && most > least { ok + 1 } else { ok };
            if let Some(act) = acts.get(next) {
                store.save_events(&id, &[act]).unwrap();
            }
        }
    }

    #[test]
    fn a_step_that_fails_fails_the_act_and_leaves_no_part_of_it() {
        let acts = acts(ACTS);
        let id = Council::of(&acts.concat().into_iter().collect()).id.clone();
        for at in 0..steps() {
            let folder = Folder::new(&format!("fails-{at}"));
            let (writer, done) = start(&folder, Broken::new(How::Fails, at));
            let mut failed = 0;
            let mut i = 0;
            while i < ACTS {
                writer.send(save(&id, i as u64, &acts[i]));
                match saved(&done, 1)[0] {
                    (_, true) => i += 1,
                    (_, false) => {
                        failed += 1;
                        assert_eq!(failed, 1, "step {at}: there is room again");
                        let log = std::fs::read(folder.0.join(id.as_str()).join("log.jsonl")).unwrap_or_default();
                        assert_eq!(log::read(&log).events.len(), acts[..i].concat().len(), "step {at}");
                    }
                }
            }
            assert_eq!(failed, 1, "step {at}");
            drop(writer);
            assert!(done.recv().is_err());
            let opened = folder.store().open(&id).unwrap();
            assert_eq!(opened.council.seq as usize, acts.concat().len(), "step {at}");
        }
    }

    #[test]
    fn acts_that_come_together_share_a_sync_and_what_follows_a_failed_one_fails() {
        let acts = acts(ACTS);
        let id = Council::of(&acts.concat().into_iter().collect()).id.clone();
        let jobs = || acts.iter().enumerate().map(|(i, act)| Job::Save { id: id.clone(), ticket: i as u64, new: i == 0, bodies: Vec::new(), events: act.clone() }).collect::<Vec<_>>();
        let folder = Folder::new("together");
        let disk = Broken::new(How::Fails, usize::MAX);
        let steps = disk.steps.clone();
        let mut store = Store::new(folder.0.clone(), Box::new(disk));
        let (tx, rx) = channel();
        round(&mut store, jobs(), &|done| drop(tx.send(done)));
        assert_eq!(saved(&rx, ACTS), (0..ACTS as u64).map(|i| (i, true)).collect::<Vec<_>>());
        // 4 folders and 2 syncs of them, then: cut, append, sync, and the new name.
        assert_eq!(steps.load(std::sync::atomic::Ordering::SeqCst), 10);

        // The text of the third does not get there.
        let folder = Folder::new("follows");
        let mut store = Store::new(folder.0.clone(), Box::new(Broken::new(How::Fails, 6)));
        let mut jobs = jobs();
        if let Job::Save { bodies, .. } = &mut jobs[2] {
            bodies.push(Kept::Evidence(hash(2), text(2)));
        }
        round(&mut store, jobs, &|done| drop(tx.send(done)));
        assert_eq!(saved(&rx, ACTS).iter().map(|(_, ok)| *ok).collect::<Vec<_>>(), [true, true, false, false, false]);
        assert_eq!(folder.store().open(&id).unwrap().council.seq as usize, acts[..2].concat().len());
        // One decided on what was not written is not written either.
        assert!(store.save_events(&id, &[&acts[3]]).is_err());
    }

    #[test]
    fn it_reads_as_well() {
        let acts = acts(2);
        let id = Council::of(&acts.concat().into_iter().collect()).id.clone();
        let folder = Folder::new("reads");
        let (writer, done) = start(&folder, Real);
        writer.send(Job::Look);
        assert!(matches!(done.recv().unwrap(), Done::Looked { all, size: 0 } if all.is_empty()));
        assert!(!folder.0.exists(), "to look makes no folder");
        writer.send(Job::Open(id.clone()));
        assert!(matches!(done.recv().unwrap(), Done::Opened(_, Err(_))));
        writer.send(save(&id, 0, &acts[0]));
        assert_eq!(saved(&done, 1), [(0, true)]);
        writer.send(Job::Thing { id: id.clone(), hash: hash(0), ticket: 5 });
        assert!(matches!(done.recv().unwrap(), Done::Thing { ticket: 5, text: Some(t) } if t == text(0)));
        writer.send(Job::Thing { id, hash: Hash("../log.jsonl".into()), ticket: 6 });
        assert!(matches!(done.recv().unwrap(), Done::Thing { ticket: 6, text: None }));
    }
}
