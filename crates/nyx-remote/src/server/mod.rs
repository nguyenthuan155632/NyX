//! The side of the Mac: it waits for phones, pairs them, shows them the
//! workspace and does what they ask through its [`Host`].

mod book;
mod connection;
mod desk;
mod devices;
mod dispatch;
mod keeper;
mod listen;
mod pairing;
mod peers;
mod pump;
mod session;
mod shared;
mod store;
mod terminal;
mod terms;
mod threads;

use std::io;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::SystemTime;

#[cfg(test)]
pub(crate) use book::Book;
pub use book::Pairing;
pub use terminal::{TermGone, TermInput};
#[cfg(test)]
pub(crate) use listen::welcome;
#[cfg(test)]
pub(crate) use store::{read as read_store, write as write_store};

use crate::id::DeviceId;
use crate::model::Workspace;
use crate::term::{CloseAnswer, TermHistory, TermScreen, TermStatus};
use crate::timing::Timing;
use shared::Shared;
use terminal::UNSUPPORTED;

/// NyX, as the server needs it. Everything here is called on a thread of the
/// server, never on the one that calls a method of [`Server`], so a host may
/// hold a lock while it calls one. It may block for a moment: that holds up
/// the phone that asked, and for [`workspace`](Host::workspace) and
/// [`notice`](Host::notice) what the phones are shown of it, and for
/// [`term_screen`](Host::term_screen) what they are shown of the terminals, but
/// nothing else.
pub trait Host: Send + Sync + 'static {
    /// What there is now. After an error it is asked for again a second later.
    fn workspace(&self) -> Result<Workspace, String>;
    /// Open a tab in the window with this id.
    fn new_tab(&self, window: u64) -> Result<(), String>;
    /// Type `text` into the pane of an agent that waits, and press Return.
    /// `text` is as the phone sent it.
    fn answer(&self, pane: u64, text: &str) -> Result<(), String>;
    /// What this host does of what not every one does: names out of
    /// [`feature`](crate::feature). A phone is told as it connects.
    fn features(&self) -> &'static [&'static str] {
        &[]
    }

    /// The screen of `pane`, all of it. Asked for when a phone opens the pane,
    /// and then after [`Server::term_changed`]; what of it is new to a phone
    /// is for the server to find out. After an error the pane is not open any
    /// more.
    fn term_screen(&self, pane: u64) -> Result<TermScreen, TermGone> {
        let _ = pane;
        Err(TermGone::Unsupported)
    }
    /// The up to `count` lines just above line number `before`, as far as they
    /// are kept: [`TermHistory::range`] has their numbers.
    fn term_history(&self, pane: u64, before: u64, count: u32) -> Result<TermHistory, String> {
        let _ = (pane, before, count);
        Err(UNSUPPORTED.into())
    }
    /// Type, press a key or paste. What one phone puts in comes in its order.
    fn term_input(&self, pane: u64, input: TermInput) -> Result<(), String> {
        let _ = (pane, input);
        Err(UNSUPPORTED.into())
    }
    /// Give the terminal another size, each from 1 to
    /// [`MAX_SIDE`](crate::limits::MAX_SIDE).
    fn term_resize(&self, pane: u64, cols: u32, rows: u32) -> Result<(), String> {
        let _ = (pane, cols, rows);
        Err(UNSUPPORTED.into())
    }
    /// Open a pane to the right of `pane`, or below it.
    fn pane_split(&self, pane: u64, right: bool) -> Result<(), String> {
        let _ = (pane, right);
        Err(UNSUPPORTED.into())
    }
    /// Close `pane`. Without `force`, not when something runs in it.
    fn pane_close(&self, pane: u64, force: bool) -> Result<CloseAnswer, String> {
        let _ = (pane, force);
        Err(UNSUPPORTED.into())
    }

    /// Something changed that the app shows. Notices come one at a time, in
    /// their order.
    fn notice(&self, what: Notice);
}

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
