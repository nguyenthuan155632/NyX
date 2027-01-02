//! The folder of all Councils, `councils/` beside the saved session:
//!
//! ```text
//! index.json            a line for each: its name, title, state, folder, last change
//! cn_7kq2mzpd/
//!   log.jsonl           every event; the truth (see `council::log`)
//!   state.json          all that comes out of the events up to one of them, to open it
//!                       quickly. It can be thrown away at any time
//!   sealed/<hash>.json  what is in an envelope, which is in no event while it is closed
//!   things/<sha256>     evidence, whole
//!   lock                held by the NyX that has it open
//! ```
//!
//! Only the thread of `council::writer` uses it.

use std::collections::{BTreeMap, BTreeSet};
use std::fs::{self, File, OpenOptions, TryLockError};
use std::io::{self, ErrorKind, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

use nyx_council::wire::Kept;
use nyx_council::{Answer, Body, Council, CouncilId, Event, Hash, Log, Wants, log::crc32};
use serde::{Deserialize, Serialize};

use super::disk::Disk;
use super::log::{self, End};

/// Most bytes of one Council, and of all.
pub const MOST: u64 = 200 * 1024 * 1024;
pub const MOST_OF_ALL: u64 = 2 * 1024 * 1024 * 1024;
/// How long a file that no event names is kept: one may be on its way to an event.
const UNNAMED: Duration = Duration::from_secs(24 * 60 * 60);

/// A line of `index.json`. All of it but the folder is in the log as well.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Entry {
    pub id: CouncilId,
    pub title: String,
    pub state: EntryState,
    /// Where it was started.
    #[serde(default)]
    pub folder: String,
    /// Milliseconds since 1970.
    #[serde(default)]
    pub at: u64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum EntryState {
    Open,
    Paused,
    Closed,
}

/// A Council as it was found.
#[derive(Debug)]
pub struct Opened {
    pub council: Council,
    /// Why it can only be read.
    pub read_only: Option<String>,
    /// What an event names and is not there.
    pub missing: Vec<Hash>,
    pub size: u64,
}

pub struct Store {
    root: PathBuf,
    disk: Box<dyn Disk>,
    /// The logs that are open, and how long each is. It is cut to that before the next
    /// line, if something went wrong with the last.
    logs: BTreeMap<CouncilId, Held>,
}

struct Held {
    length: u64,
    /// More may be in it.
    torn: bool,
    last: u64,
    size: u64,
    /// The system lets go of it when this process ends, however that happens.
    _lock: File,
}

fn other(why: impl Into<String>) -> io::Error {
    io::Error::other(why.into())
}

/// A name that is one folder in `councils/`, and no way out of it.
fn is_id(id: &CouncilId) -> bool {
    let name = id.as_str();
    (4..=40).contains(&name.len()) && name.starts_with("cn_") && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_')
}

impl Store {
    pub fn new(root: PathBuf, disk: Box<dyn Disk>) -> Self {
        Self { root, disk, logs: BTreeMap::new() }
    }

    fn of(&self, id: &CouncilId) -> PathBuf {
        self.root.join(id.as_str())
    }

    /// The list of all. Those that are not in the file, or all where it cannot be read, are
    /// made from their logs: it is written after them, and something can come between.
    pub fn index(&self) -> Vec<Entry> {
        let text = fs::read(self.root.join("index.json")).unwrap_or_default();
        let mut all = serde_json::from_slice::<Vec<Entry>>(&text).unwrap_or_default();
        all.retain(|entry| is_id(&entry.id));
        let new = self.found(&all);
        all.splice(0..0, new);
        all
    }

    /// Those in the folder that are not among `known`, the newest first.
    fn found(&self, known: &[Entry]) -> Vec<Entry> {
        let folders = fs::read_dir(&self.root).into_iter().flatten().flatten();
        let mut all: Vec<Entry> = folders
            .filter_map(|folder| {
                let id = CouncilId(folder.file_name().into_string().ok()?);
                if !is_id(&id) || known.iter().any(|entry| entry.id == id) {
                    return None;
                }
                let read = log::read(&fs::read(folder.path().join("log.jsonl")).ok()?);
                entry(&Council::of(&read.events.into_iter().collect()), String::new())
            })
            .collect();
        all.sort_by_key(|entry| std::cmp::Reverse(entry.at));
        all
    }

    pub fn save_index(&self, all: &[Entry]) -> io::Result<()> {
        let lines: Vec<String> = all.iter().map(|entry| serde_json::to_string(entry).unwrap_or_default()).collect();
        self.replace(&self.root.join("index.json"), format!("[\n{}\n]\n", lines.join(",\n")).as_bytes())
    }

    /// Puts a whole file in the place of another.
    fn replace(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        let name = path.file_name().unwrap_or_default().to_string_lossy();
        let beside = path.with_file_name(format!(".{name}.tmp"));
        self.disk.write_new(&beside, bytes).and_then(|()| self.disk.sync(&beside)).and_then(|()| self.disk.rename(&beside, path)).inspect_err(|_| drop(fs::remove_file(&beside)))
    }

    /// How much all of them take.
    pub fn size(&self) -> u64 {
        size_of(&self.root)
    }

    /// Makes the folder of a new one.
    pub fn begin(&mut self, id: &CouncilId) -> io::Result<()> {
        if !is_id(id) {
            return Err(other("that is no name of a Council"));
        }
        let own = self.of(id);
        for folder in [&self.root, &own, &own.join("sealed"), &own.join("things")] {
            self.disk.folder(folder)?;
        }
        // Tried before, and something failed then.
        self.logs.remove(id);
        // Without this a power cut could take the folder away from under its log.
        self.disk.sync(&own)?;
        self.disk.sync(&self.root)?;
        let lock = lock(&own.join("lock"))?.map_err(other)?;
        self.logs.insert(id.clone(), Held { length: 0, torn: true, last: 0, size: 0, _lock: lock });
        Ok(())
    }

    /// Reads one, and repairs what a crash left behind.
    pub fn open(&mut self, id: &CouncilId) -> io::Result<Opened> {
        if !is_id(id) {
            return Err(ErrorKind::NotFound.into());
        }
        let own = self.of(id);
        let path = own.join("log.jsonl");
        let bytes = fs::read(&path)?;
        self.logs.remove(id);
        let (lock, mut read_only) = match lock(&own.join("lock"))? {
            Ok(lock) => (Some(lock), None),
            Err(who) => (None, Some(who)),
        };
        let read = log::read(&bytes);
        match &read.end {
            End::Whole => {}
            // While another NyX writes it, its end is not ours to cut.
            End::Cut if lock.is_some() => {
                self.disk.cut(&path, read.length)?;
                self.disk.sync(&path)?;
            }
            End::Cut => {}
            End::Damaged(why) => {
                let copy = own.join("log.damaged");
                if !copy.exists() {
                    self.replace(&copy, &bytes)?;
                }
                read_only.get_or_insert(format!("Its log is damaged ({why}). All up to there can be read, and a copy is in `log.damaged`."));
            }
            End::Newer(what) => {
                read_only.get_or_insert(format!("It was made by a newer NyX ({what})."));
            }
        }
        if read.events.is_empty() {
            return Err(other("nothing of it is there"));
        }
        let mut council = self.fold(&own, read.events, &read.sums);
        if let Some(why) = &council.broken {
            read_only.get_or_insert(format!("Its log is not whole: {why}."));
        }
        let named = Named::of(council.log());
        let missing = self.bodies(&own, &named, &mut council);
        if lock.is_some() {
            sweep(&own, &named);
        }
        let size = size_of(&own);
        if let (Some(lock), None) = (lock, &read_only) {
            self.logs.insert(id.clone(), Held { length: read.length, torn: false, last: council.seq, size, _lock: lock });
        }
        Ok(Opened { council, read_only, missing, size })
    }

    /// The state after all events: from `state.json` and those after it, or from all.
    fn fold(&self, own: &Path, events: Vec<Event>, sums: &[u32]) -> Council {
        let Some((seq, mut council)) = fs::read_to_string(own.join("state.json")).ok().and_then(|text| restore(&text, sums)) else {
            return Council::of(&events.into_iter().collect());
        };
        let mut events = events;
        let later = events.split_off(seq);
        council.remember(events.into_iter().collect::<Log>());
        later.iter().for_each(|event| council.apply(event));
        council
    }

    /// Gives the words of the envelopes that are still closed back to `council`. Which
    /// files that an event names are gone.
    fn bodies(&self, own: &Path, named: &Named, council: &mut Council) -> Vec<Hash> {
        let mut missing = Vec::new();
        for hash in &named.sealed {
            let answer = fs::read(own.join("sealed").join(format!("{hash}.json"))).ok().and_then(|text| serde_json::from_slice::<Answer>(&text).ok());
            match answer.filter(|answer| answer.hash() == *hash) {
                Some(answer) => council.hold(answer),
                // Once it is open its words are in the log.
                None if named.closed.contains(hash) => missing.push(hash.clone()),
                None => {}
            }
        }
        missing.extend(named.things.iter().filter(|hash| !own.join("things").join(hash.as_str()).is_file()).cloned());
        missing
    }

    /// The whole text of a piece of evidence.
    pub fn thing(&self, id: &CouncilId, hash: &Hash) -> Option<String> {
        let plain = hash.as_str().len() == 64 && hash.as_str().bytes().all(|b| b.is_ascii_hexdigit());
        let path = (plain && is_id(id)).then(|| self.of(id).join("things").join(hash.as_str()))?;
        let text = fs::read_to_string(path).ok()?;
        (hash_of(&text) == hash.as_str()).then_some(text)
    }

    /// The first half of an act: its texts, each under its hash.
    pub fn save_bodies(&mut self, id: &CouncilId, bodies: &[Kept]) -> io::Result<()> {
        let own = self.of(id);
        let held = self.logs.get_mut(id).ok_or_else(|| other("it is not open here"))?;
        let mut folders = BTreeSet::new();
        for body in bodies {
            let (folder, name, text) = match body {
                Kept::Sealed(hash, answer) => ("sealed", format!("{hash}.json"), serde_json::to_string(answer)?),
                Kept::Evidence(hash, text) => ("things", hash.to_string(), text.clone()),
            };
            let (path, beside) = (own.join(folder).join(&name), own.join(folder).join(format!(".{name}.tmp")));
            // The same content is there once.
            if path.exists() {
                continue;
            }
            let written = self.disk.write_new(&beside, text.as_bytes()).and_then(|()| self.disk.sync(&beside)).and_then(|()| self.disk.rename(&beside, &path));
            written.inspect_err(|_| drop(fs::remove_file(&beside)))?;
            held.size += text.len() as u64;
            folders.insert(own.join(folder));
        }
        folders.iter().try_for_each(|folder| self.disk.sync(folder))
    }

    /// The second half: the lines of all these acts, and one sync for them. Nothing of them
    /// counts when this fails.
    pub fn save_events(&mut self, id: &CouncilId, acts: &[&[Event]]) -> io::Result<u64> {
        let path = self.of(id).join("log.jsonl");
        let held = self.logs.get_mut(id).ok_or_else(|| other("it is not open here"))?;
        if held.torn {
            self.disk.cut(&path, held.length)?;
            held.torn = false;
        }
        let all = || acts.iter().flat_map(|act| act.iter());
        if !all().map(|event| event.seq).eq(held.last + 1..=held.last + all().count() as u64) {
            // What came before it was not written.
            return Err(other("an event before it is missing"));
        }
        let text: String = acts.iter().map(|act| log::lines(act)).collect();
        held.torn = true;
        self.disk.append(&path, text.as_bytes())?;
        self.disk.sync(&path)?;
        if held.length == 0 {
            // The first time the name of the file is new as well.
            self.disk.sync(&self.root.join(id.as_str()))?;
        }
        held.torn = false;
        held.length += text.len() as u64;
        held.size += text.len() as u64;
        held.last += all().count() as u64;
        Ok(held.size)
    }

    /// Takes back what a failed act may have left in the log. Tried again before the next
    /// line if it does not work now.
    pub fn undo(&mut self, id: &CouncilId) {
        let path = self.of(id).join("log.jsonl");
        if let Some(held) = self.logs.get_mut(id).filter(|held| held.torn)
            && self.disk.cut(&path, held.length).and_then(|()| if held.length == 0 { Ok(()) } else { self.disk.sync(&path) }).is_ok()
        {
            held.torn = false;
        }
    }

    /// Writes `state.json` for `council`, whose last event has the checksum `sum`.
    pub fn save_state(&self, council: &Council, sum: u32) -> io::Result<()> {
        let state = council.snapshot();
        let head = serde_json::to_string(&Head { v: 1, seq: council.seq, last: format!("{sum:08x}"), sum: format!("{:08x}", crc32(state.as_bytes())) })?;
        self.replace(&self.of(&council.id).join("state.json"), format!("{head}\n{state}\n").as_bytes())
    }
}

/// The first line of `state.json`.
#[derive(Serialize, Deserialize)]
struct Head {
    v: u32,
    /// The last event in it, and the checksum that this has in the log.
    seq: u64,
    last: String,
    /// Of the state itself.
    sum: String,
}

/// The state in `text` and how many events are in it, if it is whole and fits the log.
fn restore(text: &str, sums: &[u32]) -> Option<(usize, Council)> {
    let (head, state) = text.trim_end().split_once('\n')?;
    let head: Head = serde_json::from_str(head).ok()?;
    let seq = usize::try_from(head.seq).ok()?;
    let fits = head.v == 1 && u32::from_str_radix(&head.sum, 16) == Ok(crc32(state.as_bytes())) && sums.get(seq.checked_sub(1)?).is_some_and(|sum| u32::from_str_radix(&head.last, 16) == Ok(*sum));
    Some((seq, Council::restore(state).ok().filter(|council| fits && council.seq == head.seq)?))
}

fn hash_of(text: &str) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(text.as_bytes()).iter().map(|byte| format!("{byte:02x}")).collect()
}

/// Holds the file at `path` for this process, or says who does. The system gives it back
/// when that process ends, so one that is gone is never asked.
fn lock(path: &Path) -> io::Result<Result<File, String>> {
    let mut file = OpenOptions::new().read(true).write(true).create(true).truncate(false).mode(0o600).open(path)?;
    match file.try_lock() {
        Ok(()) => {
            file.set_len(0)?;
            writeln!(file, "{}", std::process::id())?;
            Ok(Ok(file))
        }
        Err(TryLockError::WouldBlock) => {
            let who = fs::read_to_string(path).unwrap_or_default();
            Ok(Err(format!("Another NyX has it open (process {}).", who.trim())))
        }
        Err(TryLockError::Error(err)) => Err(err),
    }
}

/// The files that the events name.
struct Named {
    sealed: BTreeSet<Hash>,
    /// Those of them that are still needed.
    closed: BTreeSet<Hash>,
    things: BTreeSet<Hash>,
}

impl Named {
    fn of(log: &Log) -> Self {
        let (mut by, mut waits, mut things) = (BTreeMap::new(), BTreeSet::new(), BTreeSet::new());
        for event in log.events() {
            match &event.body {
                Body::SealedUp { envelope, hash, answer: None, seat, .. } => drop(by.insert((envelope.clone(), *seat), (hash.clone(), false))),
                Body::OpenedUp { envelope, .. } => by.iter_mut().filter(|((of, _), _)| of == envelope).for_each(|(_, (_, open))| *open = true),
                Body::Unsure { wants, .. } => {
                    if let Wants::Seal { hash, .. } = &**wants {
                        waits.insert(hash.clone());
                    }
                }
                Body::Attached { evidence } => things.extend(evidence.body.as_ref().map(|body| body.hash.clone())),
                _ => {}
            }
        }
        let sealed = log.events().filter_map(|event| match &event.body {
            Body::SealedUp { hash, answer: None, .. } => Some(hash.clone()),
            _ => None,
        });
        Self { sealed: sealed.chain(waits.iter().cloned()).collect(), closed: by.into_values().filter(|(_, open)| !open).map(|(hash, _)| hash).collect(), things }
    }
}

/// Removes the files that no event names, once they are old. What sent them never got `ok`.
fn sweep(own: &Path, named: &Named) {
    for (folder, names) in [("sealed", &named.sealed), ("things", &named.things)] {
        for file in fs::read_dir(own.join(folder)).into_iter().flatten().flatten() {
            let name = file.file_name().to_string_lossy().into_owned();
            let is_named = names.contains(&Hash(name.trim_end_matches(".json").to_string()));
            let old = file.metadata().and_then(|meta| meta.modified()).is_ok_and(|at| SystemTime::now().duration_since(at).is_ok_and(|age| age >= UNNAMED));
            if !is_named && old {
                let _ = fs::remove_file(file.path());
            }
        }
    }
}

/// What the index says of `council`. None: it did not begin.
pub fn entry(council: &Council, folder: String) -> Option<Entry> {
    council.start.as_ref()?;
    let objective = council.main().objective().map(|objective| objective.text.as_str()).unwrap_or_default();
    let title: String = objective.split_whitespace().collect::<Vec<_>>().join(" ").chars().take(nyx_council::MAX_TITLE).collect();
    let state = match (council.closed, council.paused) {
        (true, _) => EntryState::Closed,
        (_, true) => EntryState::Paused,
        _ => EntryState::Open,
    };
    let at = council.log().events().next_back().map_or(0, |event| event.at);
    Some(Entry { id: council.id.clone(), title, state, folder, at })
}

/// How many bytes the files in `folder` have. Links are not followed.
fn size_of(folder: &Path) -> u64 {
    let all = fs::read_dir(folder).into_iter().flatten().flatten();
    all.map(|entry| match entry.file_type() {
        Ok(kind) if kind.is_dir() => size_of(&entry.path()),
        Ok(kind) if kind.is_file() => entry.metadata().map_or(0, |meta| meta.len()),
        _ => 0,
    })
    .sum()
}

#[cfg(test)]
pub mod tests;
