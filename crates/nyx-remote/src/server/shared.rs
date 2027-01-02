//! What all threads of the server have in common.
//!
//! Each part has a lock of its own, and nobody holds two of them, or one while
//! it calls the host.

use std::io;
use std::sync::{Arc, LazyLock, Mutex};
use std::thread;
use std::time::SystemTime;

use super::agents::Agents;
use super::book::Book;
use super::desk::Desk;
use super::devices::Devices;
use super::errands::Errands;
use super::gaze::Gaze;
use super::notes::Notes;
use super::peers::{PeerId, Peers};
use super::terms::Terms;
use super::threads::Threads;
use super::uploads::Uploads;
use super::watches::Watches;
use super::{Host, Notice, Options};
use crate::id::{DeviceId, hex};
use crate::limits::{self, PROTOCOL};
use crate::outbox::Outbox;
use crate::sync::{lock, random};
use crate::timing::Timing;
use crate::wire::Welcome;

/// The one of this process, as [`Welcome::run`] says it.
fn run() -> String {
    static RUN: LazyLock<String> = LazyLock::new(|| hex(&random::<8>()));
    RUN.clone()
}

pub(crate) struct Shared {
    pub host: Arc<dyn Host>,
    pub timing: Timing,
    /// Without what the host does, which is asked as a phone comes.
    pub welcome: Welcome,
    pub devices: Devices,
    pub peers: Peers,
    pub desk: Desk,
    pub terms: Terms,
    pub agents: Agents,
    pub git: Watches,
    pub findings: Watches,
    pub councils: Watches,
    pub gaze: Gaze,
    pub notes: Notes,
    pub uploads: Uploads,
    pub errands: Errands,
    pub threads: Threads,
    book: Mutex<Book>,
}

impl Shared {
    pub(crate) fn new(options: Options, host: Arc<dyn Host>, timing: Timing) -> io::Result<Self> {
        Ok(Self {
            host,
            welcome: Welcome { mac: limits::name(&options.mac_name, "Mac"), nyx: options.nyx_version, proto: PROTOCOL, features: Vec::new(), limits: None, run: Some(run()) },
            devices: Devices::load(options.store)?,
            peers: Peers::default(),
            desk: Desk::default(),
            terms: Terms::default(),
            agents: Agents::default(),
            git: Watches::default(),
            findings: Watches::default(),
            councils: Watches::default(),
            gaze: Gaze::default(),
            notes: Notes::default(),
            uploads: Uploads::default(),
            errands: Errands::default(),
            threads: Threads::default(),
            book: Mutex::new(Book::new(timing.code)),
            timing,
        })
    }

    /// Look at the pairing code, or change it. It is the one that is good now,
    /// and the host is told when that is another than before.
    pub(crate) fn book<T>(&self, with: impl FnOnce(&mut Book, SystemTime) -> T) -> T {
        let now = self.timing.clock.now();
        let mut book = lock(&self.book);
        book.refresh(now);
        let result = with(&mut book, now);
        let changed = book.take_changed();
        drop(book);
        if changed {
            self.desk.tell(Notice::CodeChanged);
        }
        result
    }

    /// The peer `id` proved that it is `device`. `false` when that was
    /// unpaired in the meantime, or the server stopped.
    pub(crate) fn meet(&self, id: PeerId, device: DeviceId, outbox: &Arc<Outbox>) -> bool {
        // In this order: whoever unpairs the device now either finds the
        // connection, or did it before the second question.
        if !self.peers.know(id, device, outbox.clone()) || self.devices.key(&device).is_none() {
            return false;
        }
        self.devices.seen(&device, self.timing.clock.now());
        self.desk.tell(Notice::PeersChanged);
        true
    }

    /// The connection `id` ended.
    pub(crate) fn leave(&self, id: PeerId) {
        self.terms.leave(id);
        self.agents.leave(id);
        self.git.leave(id);
        self.findings.leave(id);
        self.councils.leave(id);
        self.gaze.leave(id);
        self.notes.leave(id);
        self.uploads.leave(id);
        if let Some(device) = self.peers.leave(id) {
            self.devices.seen(&device, self.timing.clock.now());
            self.desk.tell(Notice::PeersChanged);
        }
    }

    /// Unpair `device` and close its connections, but for `except`: that is
    /// the one it asked on, which gets a reply first. With an error it is
    /// unpaired all the same, but the file still has it.
    pub(crate) fn remove(&self, device: &DeviceId, except: Option<PeerId>) -> io::Result<bool> {
        if !self.devices.remove(device) {
            return Ok(false);
        }
        self.peers.cut(device, except);
        self.desk.tell(Notice::DevicesChanged);
        self.devices.save().map(|()| true)
    }

    /// Run `work` on a thread that `stop` waits for.
    pub(crate) fn spawn(self: &Arc<Self>, name: &str, work: impl FnOnce(Arc<Shared>) + Send + 'static) -> io::Result<()> {
        self.threads.begin();
        let running = Running(self.clone());
        thread::Builder::new().name(name.into()).spawn(move || work(running.0.clone()))?;
        Ok(())
    }
}

/// A thread that is counted, also when it panics or never starts.
struct Running(Arc<Shared>);

impl Drop for Running {
    fn drop(&mut self) {
        self.0.threads.end();
    }
}
