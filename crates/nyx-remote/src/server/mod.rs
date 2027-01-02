//! The side of the Mac: it waits for phones, pairs them, shows them the
//! workspace and does what they ask through its [`Host`].

mod agent;
mod agents;
mod book;
mod connection;
mod council;
mod desk;
mod devices;
mod dispatch;
mod errands;
mod findings;
mod gaze;
mod git;
mod host;
mod keeper;
mod listen;
mod look;
mod looks;
mod notes;
mod pairing;
mod peers;
mod plan;
mod pump;
mod session;
mod shared;
mod store;
mod tabs;
mod terminal;
mod terms;
mod threads;
mod uploads;
mod usage;
mod watches;
mod workspaces;

use std::collections::BTreeSet;
use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

#[cfg(test)]
pub(crate) use book::Book;
pub use agent::{AgentAnswer, AgentGone};
pub use book::Pairing;
pub use findings::FindingMark;
pub use host::Host;
#[cfg(test)]
pub(crate) use plan::{Due, Plan};
pub use terminal::{TermGone, TermInput};
pub use uploads::{Upload, UploadIs};
#[cfg(test)]
pub(crate) use listen::welcome;
#[cfg(test)]
pub(crate) use store::{read as read_store, write as write_store};

use crate::agent::AgentChange;
use crate::whose::Whose;
use crate::id::DeviceId;
#[cfg(doc)]
use crate::limits;
use crate::look::LookTarget;
use crate::note::Note;
use crate::term::TermStatus;
use crate::timing::Timing;
use crate::topic::Topic;
use shared::Shared;

/// What changed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Notice {
    /// A phone was paired. [`Notice::DevicesChanged`] comes after it.
    Paired { device: Device },
    /// [`Server::devices`] has others now.
    DevicesChanged,
    /// There is another code while pairing is open: the time of the last one
    /// was up, it was used, or it was tried wrong too often.
    CodeChanged,
    /// A device connected, or went.
    PeersChanged,
}

/// A phone that was paired.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Device {
    pub id: DeviceId,
    /// As the phone calls itself.
    pub name: String,
    pub paired_at: SystemTime,
    /// When it last connected or went. In whole seconds.
    pub last_seen: SystemTime,
    /// It was given its key and has not come with it yet. It may not have got
    /// it: one that does not come within ten minutes is not paired any more.
    pub awaited: bool,
    pub connected: bool,
}

#[derive(Clone, Debug)]
pub struct Options {
    /// Where to listen; 0 for any port that is free.
    pub port: u16,
    /// The file with the paired devices. It holds their keys, and only the
    /// user can read it.
    pub store: PathBuf,
    /// What the phones call this Mac.
    pub mac_name: String,
    pub nyx_version: String,
}

/// What most apps leave as it is.
#[derive(Clone, Default)]
pub(crate) struct Setup {
    pub timing: Timing,
    /// Listen on 127.0.0.1 alone, for which no firewall asks anybody. Not only
    /// tests: see [`Server::start_on_loopback`].
    pub loopback: bool,
}

/// The server, for as long as this is kept: it stops when dropped.
pub struct Server {
    pub(crate) shared: Arc<Shared>,
    port: u16,
}

impl Server {
    /// Listen for phones. Fails when the port is taken, or when the file with
    /// the devices is there and cannot be read: to go on without it would
    /// unpair every phone.
    pub fn start(options: Options, host: Arc<dyn Host>) -> io::Result<Self> {
        Self::start_with(options, host, Setup::default())
    }

    /// As [`start`](Self::start), but on 127.0.0.1 alone: nothing on any network
    /// reaches the port. For phones that come through a forwarder on this
    /// machine, as `tailscale serve` is one.
    pub fn start_on_loopback(options: Options, host: Arc<dyn Host>) -> io::Result<Self> {
        Self::start_with(options, host, Setup { loopback: true, ..Setup::default() })
    }

    pub(crate) fn start_with(options: Options, host: Arc<dyn Host>, setup: Setup) -> io::Result<Self> {
        let listener = listen::bind(options.port, setup.loopback)?;
        let port = listener.local_addr()?.port();
        let shared = Arc::new(Shared::new(options, host, setup.timing)?);
        // Dropped on an error below, this ends the thread that runs already.
        let server = Self { shared: shared.clone(), port };
        shared.spawn("remote keeper", |shared| keeper::run(&shared))?;
        shared.spawn("remote terminals", |shared| pump::run(&shared))?;
        shared.spawn("remote git", |shared| shared.git.run(&shared))?;
        shared.spawn("remote findings", |shared| shared.findings.run(&shared))?;
        shared.spawn("remote councils", |shared| shared.councils.run(&shared))?;
        shared.spawn("remote looks", |shared| shared.gaze.run(&shared))?;
        shared.spawn("remote listener", move |shared| listen::run(&shared, &listener))?;
        Ok(server)
    }

    pub fn port(&self) -> u16 {
        self.port
    }

    /// The workspace may have changed. Cheap, and right to call too often: the
    /// host is asked at most five times a second, only while a phone watches,
    /// and what a phone has already is not sent to it again.
    pub fn changed(&self) {
        self.shared.desk.changed();
    }

    /// The screen of `pane` may have changed. Right to call from any thread and
    /// as often as something is read for it: that costs next to nothing, and
    /// nothing at all while no phone has a pane open. The host is asked for the
    /// screen some 30 times a second at most, and always once after the last
    /// change.
    pub fn term_changed(&self, pane: u64) {
        self.shared.terms.changed(pane);
    }

    /// `pane` is over. Who has it open sees its last screen, if the host still
    /// has one, then is told why, and has it open no more. When the pane does
    /// not exist any more, [`Host::term_screen`] has to say so by now: a phone
    /// may be opening it at this moment.
    pub fn term_gone(&self, pane: u64, status: TermStatus) {
        self.shared.terms.gone(pane, status);
    }

    /// The conversation of the agent in `pane` changed, and how. What comes from
    /// several threads has to come in the order in which it happened. The host
    /// is not asked for anything, and it never waits for a phone. While no
    /// phone has the conversation open, it costs next to nothing.
    ///
    /// Of an item that changed there has to be all of it. An item that is
    /// older than those of [`Host::agent_view`] is not one of the upserts: it
    /// would be taken for a new one.
    pub fn agent_changed(&self, pane: u64, change: AgentChange) {
        self.shared.agents.changed(&pane.into(), change);
    }

    /// Whether a phone has the conversation of `pane` open, or is about to: a
    /// host that reads it only for that can stop when none has.
    pub fn agent_is_open(&self, pane: u64) -> bool {
        self.shared.agents.is_open(&pane.into())
    }

    /// The same as [`agent_changed`](Self::agent_changed) for the subagent that the
    /// step `item` started.
    pub fn agent_sub_changed(&self, pane: u64, item: &str, change: AgentChange) {
        self.shared.agents.changed(&Whose::sub(pane, item), change);
    }

    pub fn agent_sub_is_open(&self, pane: u64, item: &str) -> bool {
        self.shared.agents.is_open(&Whose::sub(pane, item))
    }

    /// The repository with the id `repo` may have changed: its files, its branch
    /// or the agent in it. Right to call too often, as
    /// [`changed`](Self::changed) is, and as cheap: the host is asked at most
    /// five times a second for each, only for what a phone watches, and what a
    /// phone has already is not sent to it again.
    pub fn git_changed(&self, repo: &str) {
        git::changed(&self.shared, repo);
    }

    /// Another repository may be there, or one less.
    pub fn git_repos_changed(&self) {
        self.shared.git.changed(&Topic::GitRepos);
    }

    /// A review or a finding may have changed, or who can take a request for
    /// one: an agent that began, went or has something else to do. As cheap as
    /// [`git_changed`](Self::git_changed).
    pub fn findings_changed(&self) {
        self.shared.findings.changed(&Topic::Findings);
    }

    /// Something in the Council with this id may have changed, in any branch of it.
    /// As cheap as [`git_changed`](Self::git_changed). Whether the list has to say
    /// something else is for [`councils_changed`](Self::councils_changed), which
    /// is right to call each time as well.
    pub fn council_changed(&self, council: &str) {
        self.shared.councils.changed_where(|topic| matches!(topic, Topic::Council { council: other, .. } if other == council));
    }

    /// Another Council may be there, one less, or one needs the person for
    /// something else. Also when a pane was kept on the Mac, or is no more.
    pub fn councils_changed(&self) {
        self.shared.councils.changed(&Topic::Councils);
    }

    /// `target` looks different now, so a phone that looks at it need not wait
    /// for the next time that it is looked at anyway. After what a phone did to
    /// a page, for one. Right to call too often: the host is asked for a shot at
    /// most twice a second for each phone, and not at all when none looks.
    pub fn look_changed(&self, target: LookTarget) {
        self.shared.gaze.changed(&target, self.shared.timing.look);
    }

    /// Which device looks at what, once for each: what it has pictures sent of as
    /// they change, and what it got one of in the last ten seconds. A phone that
    /// is sent nothing but errors does not look. For the person at the Mac to see.
    pub fn looks(&self) -> Vec<(DeviceId, LookTarget)> {
        let seen = self.shared.gaze.seen();
        let known: BTreeSet<_> = seen.into_iter().filter_map(|(peer, target)| Some((self.shared.peers.device(peer)?, target))).collect();
        known.into_iter().collect()
    }

    /// Send `note` to every phone that watches the notes, and keep it for those
    /// that come later: the last [`MAX_NOTES`](limits::MAX_NOTES) are kept, in
    /// memory, and fewer when their pictures are large. It waits for no phone.
    /// The id of the note, or why it is not sent: the picture is none, or too
    /// large.
    pub fn show(&self, note: Note) -> Result<u64, String> {
        self.shared.notes.add(note, self.shared.timing.clock.now())
    }

    /// Forget the notes from `pane`: a phone that comes later gets none of them,
    /// and their pictures are gone. A phone that has one keeps what it has.
    pub fn forget_notes(&self, pane: u64) {
        self.shared.notes.forget(pane);
    }

    /// Let phones pair, with the code that is returned. When they can already,
    /// that is the one there is.
    pub fn open_pairing(&self) -> Pairing {
        let pairing = self.shared.book(|book, now| book.open(now));
        self.shared.desk.poke();
        pairing
    }

    /// The code that is good now, while pairing is open.
    pub fn pairing(&self) -> Option<Pairing> {
        self.shared.book(|book, _| book.pairing())
    }

    /// For how long nobody can pair, whatever code they type: there were too many
    /// wrong ones. `None` when they can, or could if pairing was open.
    pub fn pairing_pauses(&self) -> Option<Duration> {
        self.shared.book(|book, now| book.pauses(now))
    }

    /// Let no more phones pair. The code is void.
    pub fn close_pairing(&self) {
        self.shared.book(|book, _| book.close());
    }

    /// The paired devices, in the order they were paired.
    pub fn devices(&self) -> Vec<Device> {
        let connected = self.shared.peers.connected();
        self.shared.devices.list().iter().map(|record| record.device(connected.contains(&record.id))).collect()
    }

    /// Unpair a device and close its connections at once. `false` when there
    /// is none with this id. With an error the device is out as long as this
    /// server runs, but the file still has it.
    pub fn remove(&self, device: &DeviceId) -> io::Result<bool> {
        self.shared.remove(device, None)
    }

    /// Close the port and every connection, and end all threads. A call to
    /// the host that is under way gets a second to return; after that it is
    /// left to end by itself, so a host that waits for the thread that calls
    /// this does not hang. Nothing starts again.
    pub fn stop(&self) {
        if self.shared.peers.stop() {
            self.shared.desk.stop();
            self.shared.terms.stop();
            self.shared.git.stop();
            self.shared.findings.stop();
            self.shared.councils.stop();
            self.shared.gaze.stop();
            // Only once: later the port may be somebody else's.
            listen::wake(self.port);
        }
        self.shared.threads.wait(self.shared.timing.stop);
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop();
    }
}
