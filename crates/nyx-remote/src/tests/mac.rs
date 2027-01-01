//! A Mac to connect to: a server with a made-up host, a clock that is set by
//! hand and a folder that goes with it.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant, SystemTime};

use crate::client::connect_with;
use crate::limits::PROTOCOL;
use crate::server::Setup;
use crate::timing::{Clock, Timing};
use crate::{ConnectError, Credentials, Event, Host, Kind, Layout, Notice, Options, PairError, Paired, Pane, RequestError, Server, Session, State, Tab, Window, Workspace, pair};

/// Longer than anything here takes, however busy the machine is.
pub(super) const LONG: Duration = Duration::from_secs(20);

/// The window for which the made-up host panics.
pub(super) const PANIC: u64 = 666;

/// A folder of its own, gone with all in it when dropped.
pub(super) struct Folder(PathBuf);

impl Folder {
    pub(super) fn new() -> Self {
        static COUNT: AtomicUsize = AtomicUsize::new(0);
        let name = format!("nyx-remote-{}-{}", std::process::id(), COUNT.fetch_add(1, Ordering::Relaxed));
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    pub(super) fn path(&self) -> &Path {
        &self.0
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A clock that stands still until it is moved.
pub(super) struct Hand(AtomicU64);

impl Hand {
    pub(super) fn new() -> Self {
        Self(AtomicU64::new(1_800_000_000))
    }

    pub(super) fn forward(&self, seconds: u64) {
        self.0.fetch_add(seconds, Ordering::Relaxed);
    }

    pub(super) fn back(&self, seconds: u64) {
        self.0.fetch_sub(seconds, Ordering::Relaxed);
    }
}

impl Clock for Hand {
    fn now(&self) -> SystemTime {
        SystemTime::UNIX_EPOCH + Duration::from_secs(self.0.load(Ordering::Relaxed))
    }
}

/// What the server asked of the app.
pub(super) struct Fake {
    pub workspace: Mutex<Result<Workspace, String>>,
    /// How often the workspace was asked for.
    pub asked: AtomicUsize,
    /// What was to be done, in words.
    pub done: Mutex<Vec<String>>,
    /// Why nothing is done, if so.
    pub refusal: Mutex<Option<String>>,
    /// Locked by a test that wants the host to hang.
    pub hold: Mutex<()>,
    notices: Mutex<Sender<Notice>>,
}

impl Fake {
    pub(super) fn act(&self, what: String) -> Result<(), String> {
        self.done.lock().unwrap().push(what);
        self.refusal.lock().unwrap().clone().map_or(Ok(()), Err)
    }

    pub(super) fn asked(&self) -> usize {
        self.asked.load(Ordering::SeqCst)
    }
}

impl Host for Fake {
    fn workspace(&self) -> Result<Workspace, String> {
        self.asked.fetch_add(1, Ordering::SeqCst);
        let _hold = self.hold.lock();
        self.workspace.lock().unwrap().clone()
    }

    fn new_tab(&self, window: u64) -> Result<(), String> {
        assert_ne!(window, PANIC, "the test wants it");
        self.act(format!("new tab in {window}"))
    }

    fn answer(&self, pane: u64, text: &str) -> Result<(), String> {
        self.act(format!("{text:?} into {pane}"))
    }

    fn notice(&self, what: Notice) {
        let _ = self.notices.lock().unwrap().send(what);
    }
}

/// A workspace with one tab, called `title`.
pub(super) fn workspace(title: &str) -> Workspace {
    let pane = Pane { id: 7, name: "agent".into(), kind: Kind::Agent, state: State::Waiting, detail: None, since: Some(1_790_000_000), question: Some("Go on?".into()), ask: None, info: None };
    let tab = Tab { id: 3, title: title.into(), named: false, folder: Some("/src/shop".into()), branch: Some("main".into()), layout: Layout::Pane { pane: 7 }, panes: vec![pane] };
    Workspace { windows: vec![Window { id: 1, number: 1, tabs: vec![tab] }] }
}

pub(super) struct Mac {
    pub server: Server,
    pub host: Arc<Fake>,
    pub clock: Arc<Hand>,
    pub timing: Timing,
    pub folder: Folder,
    notices: Receiver<Notice>,
}

/// Times that no test reaches by accident, but for `gap`, which every push
/// may have to wait for. Nothing writes to the folder once a server stopped:
/// it is waited for.
pub(super) fn times() -> Timing {
    Timing { handshake: LONG, silence: LONG, ping: LONG, stop: LONG, gap: Duration::from_millis(20), retry: Duration::from_millis(20), frame: Duration::from_millis(10), look: Duration::from_millis(20), upload: LONG, ..Timing::default() }
}

impl Mac {
    pub(super) fn new() -> Self {
        Self::with(times())
    }

    pub(super) fn with(timing: Timing) -> Self {
        Self::at(Folder::new(), timing)
    }

    /// One whose clock is set by hand, with its devices in `folder`.
    pub(super) fn at(folder: Folder, timing: Timing) -> Self {
        let clock = Arc::new(Hand::new());
        let timing = Timing { clock: clock.clone(), ..timing };
        Self::ticking(folder, timing, clock)
    }

    /// One that goes by the clock in `timing`.
    pub(super) fn ticking(folder: Folder, timing: Timing, clock: Arc<Hand>) -> Self {
        Self::hosted(folder, timing, clock, |host| host)
    }

    /// One whose server asks what `with` makes of the usual host.
    pub(super) fn hosted(folder: Folder, timing: Timing, clock: Arc<Hand>, with: impl FnOnce(Arc<Fake>) -> Arc<dyn Host>) -> Self {
        let (sender, notices) = mpsc::channel();
        let host = Arc::new(Fake {
            workspace: Mutex::new(Ok(workspace("one"))),
            asked: AtomicUsize::new(0),
            done: Mutex::default(),
            refusal: Mutex::default(),
            hold: Mutex::default(),
            notices: Mutex::new(sender),
        });
        let options = Options { port: 0, store: folder.path().join("remote/devices.json"), mac_name: "Studio".into(), nyx_version: "1.2.3".into() };
        let server = Server::start_with(options, with(host.clone()), Setup { timing: timing.clone(), loopback: true }).unwrap();
        Self { server, host, clock, timing, folder, notices }
    }

    /// Stop, and hand on the folder.
    pub(super) fn stop(self) -> Folder {
        self.server.stop();
        self.folder
    }

    pub(super) fn addr(&self) -> String {
        format!("127.0.0.1:{}", self.server.port())
    }

    pub(super) fn try_code(&self, code: &str, name: &str) -> Result<Paired, PairError> {
        pair(&[self.addr()], code, name, LONG)
    }

    /// Pair a phone with the code that is good now.
    pub(super) fn pair(&self, name: &str) -> Credentials {
        let code = self.server.open_pairing().code;
        self.try_code(&code, name).unwrap().credentials()
    }

    pub(super) fn connect(&self, credentials: &Credentials) -> Result<Session, ConnectError> {
        connect_with(&self.addr(), credentials, "0.1", &[], LONG, &self.timing)
    }

    /// A phone that understands what these features send.
    pub(super) fn knowing(&self, credentials: &Credentials, knows: &[&str]) -> Session {
        connect_with(&self.addr(), credentials, "0.1", knows, LONG, &self.timing).unwrap()
    }

    pub(super) fn session(&self, credentials: &Credentials) -> Session {
        self.connect(credentials).unwrap()
    }

    /// The next notice.
    pub(super) fn notice(&self) -> Notice {
        self.notices.recv_timeout(LONG).expect("a notice")
    }

    /// Whether there was a notice that nobody took.
    pub(super) fn quiet(&self) -> bool {
        self.notices.recv_timeout(Duration::from_millis(30)).is_err()
    }

    /// Have the app show `title`, and say so.
    pub(super) fn change(&self, title: &str) {
        *self.host.workspace.lock().unwrap() = Ok(workspace(title));
        self.server.changed();
    }
}

/// The title that `session` is shown next.
pub(super) fn title(session: &Session) -> String {
    match session.next_event(LONG) {
        Some(Event::Workspace { workspace }) => workspace.windows[0].tabs[0].title.clone(),
        other => panic!("no workspace but {other:?}"),
    }
}

/// Why `session` ended, once it did.
pub(super) fn closed(session: &Session) -> String {
    let until = Instant::now() + LONG;
    loop {
        match session.next_event(until.saturating_duration_since(Instant::now())) {
            Some(Event::Closed { reason }) => return reason,
            Some(_) => {}
            None => panic!("the session is still open"),
        }
    }
}

/// The words in which the Mac refused.
pub(super) fn refused<T: std::fmt::Debug>(outcome: Result<T, RequestError>) -> String {
    match outcome {
        Err(RequestError::Refused(why)) => why,
        other => panic!("not refused but {other:?}"),
    }
}

/// Wait until `is` holds.
pub(super) fn until(what: &str, is: impl Fn() -> bool) {
    let end = Instant::now() + LONG;
    while !is() {
        assert!(Instant::now() < end, "never came: {what}");
        std::thread::sleep(Duration::from_millis(2));
    }
}

#[test]
fn a_session_is_for_several_threads() {
    fn shared<T: Send + Sync>() {}
    shared::<Session>();
    shared::<Server>();
    assert_eq!(PROTOCOL, 1);
}
