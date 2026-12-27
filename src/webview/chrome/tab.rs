//! One page of the shared Chrome, as a pane has it: a thread of its own takes
//! what the app wants of it and what Chrome tells of it, in one line, and
//! never keeps the app waiting. What happens in the page is told with the same
//! events as a WebKit view's (see `browser::Event`), so that `browsing::Page`
//! needs not know which it is.
//!
//! What a page may not do is stopped here, in the browser and not by the
//! page's own script:
//! - Every document, also after a redirect, is stopped before it is asked for
//!   when its address is not one of the web, and a form is not sent twice
//!   (see `paused`).
//! - An address of another program (`mailto:`) is no document, and is handed to
//!   none (see `acts`).
//! - A window it opens stands still from the start and is closed; where it was
//!   to go opens as the app says (see `windowed`).
//! - A chooser for files, a dialog and a download wait for the app.
//! - Sign-ins that a server asks for and bad certificates are declined.
//! - Permissions are denied in all of Chrome (see `engine`).

use std::collections::{HashMap, VecDeque};
use std::io::ErrorKind;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use nyx_sight::cdp::Subscription;
use nyx_sight::{Viewport, base64};
use serde::Deserialize;
use serde_json::{Value, json};

use super::context::Context;
use super::engine::{Engine, Opened, SCALE, lock};
use super::keys;
use super::live::Live;
use crate::pagescript;
use crate::webview::browser::{self, Answer, Dialog, Event, Failure, Fetched, Loads, State, Taken};

/// The world NyX's scripts run in, apart from the page's.
const WORLD: &str = "NyX";
const VIEW: &str = include_str!("world.js");
/// How long a window has to say where it goes.
const WINDOW: Duration = Duration::from_secs(3);
/// How soon the history is asked for again while Chrome puts a new page in the
/// place of the old one, and how often at most.
const SWAPS: Duration = Duration::from_millis(10);
const MOST_SWAPS: u32 = 200;
/// Most addresses remembered with the time they were asked for.
const MOST_ASKED: usize = 64;
/// How deep frames in frames are looked into.
const DEEPEST: usize = 16;
/// Most scripts that wait for a page to run in.
const MOST_HELD: usize = 256;
/// What is told of a Chrome that is gone.
const STOPPED: &str = "Chrome stopped; loading the page again starts it";
/// The same of a page that was in no profile.
const STOPPED_APART: &str = "Chrome stopped, and the logins of this page are gone with it; loading the page again starts it";
const CRASHED: &str = "The page crashed; it can be loaded again";
const CLOSED: &str = "The page was closed; it can be loaded again";
const NOT_AGAIN: &str = "Loading it again would send the form again";
/// Why a download ends with its page.
const FROM_GONE: &str = "the page it came from is gone";

/// Most such clicks in a row that are told of.
const MOST_STRAYS: u32 = 5;
/// How long after a click for a tab a page may ask for its tab.
const ASKS_TAB: Duration = Duration::from_secs(1);
/// How long the person's mouse and keys wait for a click of an agent at most.
const HANDS: Duration = Duration::from_secs(1);
const HELD: &str = "the person holds the mouse down on the page, so nothing was done; do it again";
const TAKEN: &str = "the person took over, so nothing more was done";
const LEFT: &str = "the page went to another before anything was done to it; read it again";
/// In the place of a script's tag: what the person did is under way.
const PERSONS: u64 = u64::MAX;
/// Settles once the page has drawn, or could have.
const FRAME: &str = "new Promise((go) => { const late = setTimeout(go, 50); requestAnimationFrame(() => { clearTimeout(late); setTimeout(go); }); })";

/// Chrome does not tell of the end of an answer that no script reads (a page
/// that only asks whether it was saved): how long more of it is waited for,
/// when it said how long it is and when not.
const UNREAD: Duration = Duration::from_millis(300);
const UNREAD_LONG: Duration = Duration::from_secs(1);

/// What a page session is listened to for.
const HEARS: &[&str] = &[
    "Fetch.authRequired",
    "Fetch.requestPaused",
    "Input.dragIntercepted",
    "Inspector.targetCrashed",
    "Network.dataReceived",
    "Network.loadingFailed",
    "Network.loadingFinished",
    "Network.requestWillBeSent",
    "Network.responseReceived",
    "Page.domContentEventFired",
    "Page.fileChooserOpened",
    "Page.frameAttached",
    "Page.frameDetached",
    "Page.frameNavigated",
    "Page.frameRequestedNavigation",
    "Page.frameStartedNavigating",
    "Page.frameStoppedLoading",
    "Page.javascriptDialogClosed",
    "Page.javascriptDialogOpening",
    "Page.loadEventFired",
    "Page.navigatedWithinDocument",
    "Page.windowOpen",
    "Runtime.bindingCalled",
    "Runtime.executionContextCreated",
    "Runtime.executionContextDestroyed",
    "Runtime.executionContextsCleared",
    "Security.certificateError",
    "Target.attachedToTarget",
    "Target.detachedFromTarget",
];
/// The same of the browser itself.
const HEARS_OF_ALL: &[&str] = &["Browser.downloadProgress", "Browser.downloadWillBegin", "Target.targetDestroyed", "Target.targetInfoChanged"];

/// What the tab tells the app.
pub enum Told {
    Event(Event),
    /// There is a newer picture of the page (see `Live::take`).
    Picture,
    /// The pointer's shape, as CSS names it.
    Shape(String),
    /// Where text goes: x, y, width and height in the view.
    Caret([f64; 4]),
    List(List),
    /// For the person's clipboard.
    Copied(String),
}

/// A list the page wants the person to choose from.
#[derive(Debug, Deserialize)]
pub struct List {
    /// Its top left, in the view.
    pub at: [f64; 2],
    pub rows: Vec<Row>,
    /// The row chosen now.
    pub on: i64,
}

#[derive(Debug, Deserialize)]
pub struct Row {
    pub name: String,
    pub off: bool,
    pub group: String,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Mods {
    pub option: bool,
    pub ctrl: bool,
    pub cmd: bool,
    pub shift: bool,
}

impl Mods {
    fn bits(self) -> u8 {
        u8::from(self.option) | u8::from(self.ctrl) << 1 | u8::from(self.cmd) << 2 | u8::from(self.shift) << 3
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Button {
    None,
    Left,
    Middle,
    Right,
}

impl Button {
    fn name(self) -> &'static str {
        match self {
            Button::None => "none",
            Button::Left => "left",
            Button::Middle => "middle",
            Button::Right => "right",
        }
    }

    fn bit(self) -> u8 {
        match self {
            Button::None => 0,
            Button::Left => 1,
            Button::Right => 2,
            Button::Middle => 4,
        }
    }
}

/// What the person does in the view. Places are in its points, from the top
/// left.
#[derive(Clone, Debug, PartialEq)]
pub enum Input {
    Move { x: f64, y: f64, held: Button, mods: Mods },
    Press { x: f64, y: f64, button: Button, clicks: u32, mods: Mods },
    Release { x: f64, y: f64, button: Button, clicks: u32, mods: Mods },
    Wheel { x: f64, y: f64, dx: f64, dy: f64, mods: Mods },
    Key(KeyPress),
    KeyUp(KeyPress),
    /// An input method shows what it composes; nothing ends it.
    Compose { text: String, from: usize, to: usize },
    /// Text that no single key makes.
    Text(String),
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct KeyPress {
    /// As a page knows it: `key`, `code` and the old number.
    pub key: String,
    pub code: &'static str,
    pub number: u32,
    /// What it types.
    pub text: String,
    pub mods: Mods,
    pub repeat: bool,
    pub keypad: bool,
    /// What it does in a text, as Chrome names it (`moveLeft`).
    pub commands: Vec<String>,
}

/// What the app wants of the page, and what Chrome tells of it.
pub enum Msg {
    Load { url: String, made: bool },
    Back,
    Forward,
    Reload,
    Stop,
    Eval { tag: u64, script: String, gesture: bool },
    /// The person has the page: nothing more is done of a click, a key or
    /// typing of an agent.
    Halt,
    Shot { tag: u64 },
    Size { width: f64, height: f64 },
    /// The page has not the size it was given any more.
    Shrunk,
    Zoom(f64),
    Find { text: String, forward: bool },
    FindClear,
    Source { tag: u64 },
    /// Whether what is on the list of ad hosts is not to load.
    Ads(bool),
    Input(Input),
    Copy { cut: bool },
    Paste(String),
    Choose(i64),
    DialogAnswer { id: u64, answer: Answer },
    FilesAnswer { id: u64, files: Vec<PathBuf> },
    DownloadTo { id: u64, path: PathBuf },
    DownloadCancel { id: u64 },
    /// A window the page of target `of` opened, standing still, and where it
    /// said that it goes, if it did.
    Window { of: String, target: String, session: String, url: String },
    /// From the page with this number (see `Tab::page`).
    Heard(u64, nyx_sight::cdp::Event),
    Then(u64, Then),
    /// Chrome is gone.
    Gone(u64),
    End,
}

type Then = Box<dyn FnOnce(&mut Tab) + Send>;
type Out = Arc<dyn Fn(Told) + Send + Sync>;

/// Tells its tab that no more comes of a connection, by being let go.
struct Hears {
    page: u64,
    tx: Mutex<Sender<Msg>>,
}

impl Hears {
    fn tell(&self, event: nyx_sight::cdp::Event) {
        let _ = lock(&self.tx).send(Msg::Heard(self.page, event));
    }
}

impl Drop for Hears {
    fn drop(&mut self) {
        let _ = lock(&self.tx).send(Msg::Gone(self.page));
    }
}

/// A navigation of the page under way.
struct Going {
    url: String,
    /// Chrome's name for its load; empty until that is told.
    loader: String,
    /// NyX asked for it.
    ours: bool,
    /// It loads a page there was once more.
    again: bool,
    /// The page to come is the answer to a form.
    posts: bool,
    since: Instant,
}

/// What a script of NyX's wants done before it goes on (see `page.js`).
#[derive(Deserialize)]
struct Handed {
    hand: Vec<Hand>,
    n: u64,
    /// What it is for is done: the rest only looks what became of it.
    #[serde(default)]
    did: bool,
}

/// Places are in points of the page.
#[derive(Deserialize)]
#[serde(try_from = "Vec<Value>")]
enum Hand {
    Move(f64, f64),
    /// With these keys (see `Mods::bits`), as which click of a double one; and
    /// let go again.
    Press(f64, f64, u8, u8),
    Release(f64, f64, u8, u8),
    /// Of a drag (see `drag`): the button goes down as soon as Chrome hands
    /// over what it drags, the mouse goes on, Chrome is waited for, and it is
    /// let go there, or called off.
    Grab(f64, f64),
    Hold(f64, f64),
    Drag(f64, f64),
    Lifted,
    Drop(f64, f64),
    Off,
    Back(f64, f64),
    Tell(f64, f64, drag::Last, Value),
    Loose,
    /// One of those an agent may press, by its name, down and up.
    Key(String),
    KeyUp(KeyPress),
    /// One that a text ends with, which types nothing by itself: its `key`,
    /// `code` and number.
    Down(String, String, u32),
    Up(String, String, u32),
    /// A new line in an editor, without a key for it.
    Line,
    Text(String),
    /// A moment in which the page draws.
    Frame,
}

impl Hand {
    /// Whether the page has yet to be pressed: so far nothing was done to it.
    fn comes(&self) -> bool {
        matches!(self, Hand::Move(..) | Hand::Frame)
    }
}

impl TryFrom<Vec<Value>> for Hand {
    type Error = String;

    fn try_from(list: Vec<Value>) -> Result<Hand, String> {
        let text = |n: usize| list.get(n).and_then(Value::as_str).map(String::from).ok_or("no text");
        let at = |n: usize| list.get(n).and_then(Value::as_f64).ok_or("no number");
        Ok(match text(0)?.as_str() {
            "move" => Hand::Move(at(1)?, at(2)?),
            "press" => Hand::Press(at(1)?, at(2)?, at(3)? as u8, at(4)? as u8),
            "grab" => Hand::Grab(at(1)?, at(2)?),
            "drag" => Hand::Drag(at(1)?, at(2)?),
            "lifted" => Hand::Lifted,
            "drop" => Hand::Drop(at(1)?, at(2)?),
            "off" => Hand::Off,
            "key" => Hand::Key(text(1)?),
            "down" => Hand::Down(text(1)?, text(2)?, at(3)? as u32),
            "up" => Hand::Up(text(1)?, text(2)?, at(3)? as u32),
            "line" => Hand::Line,
            "text" => Hand::Text(text(1)?),
            "frame" => Hand::Frame,
            other => return Err(format!("nothing is known of {other:?}")),
        })
    }
}

/// A question of the page.
enum Asked {
    Dialog { session: String },
    Files { session: String, node: i64, many: bool },
}

struct Download {
    id: u64,
    to: Option<PathBuf>,
    complete: bool,
}

/// A window of the page that has not said where it goes.
struct Window {
    target: String,
    until: Instant,
    _heard: Subscription,
}

/// A frame of the page.
#[derive(Default)]
struct Part {
    url: String,
    /// The frame it is in; none has the page itself.
    parent: Option<String>,
    /// The session it runs in.
    session: String,
}

/// The session of a frame that runs elsewhere.
struct Elsewhere {
    /// The session that told of it, and goes before it.
    from: String,
    _heard: Subscription,
}

/// Where a script runs: a session, and a world there.
type World = (String, i64);

/// What is done with the answer of a script that waited for its world.
type Held = Box<dyn FnOnce(&mut Tab, Result<String, String>) + Send>;

/// What another thread may ask of a download at any time.
pub type Progress = Arc<Mutex<HashMap<u64, (u64, Option<u64>)>>>;

pub struct Tab {
    pane: u64,
    engine: Engine,
    tx: Sender<Msg>,
    out: Out,
    state: Arc<Mutex<State>>,
    dead: Arc<Mutex<bool>>,
    progress: Progress,
    live: Arc<Live>,
    /// The page there is, and how many there were: what is still told of one
    /// before it is not listened to.
    page: Option<Opened>,
    pages: u64,
    /// Where its cookies and logins are, when not in the profile. Let go after
    /// the page.
    context: Option<Arc<Context>>,
    hearing: Vec<Subscription>,
    /// The world of NyX's scripts in each frame, by the frame.
    worlds: HashMap<String, World>,
    /// Those that wait for it.
    held: Vec<(Value, Held)>,
    /// What is told once it is known where in the history the new page is.
    after: Option<Vec<Event>>,
    going: Option<Going>,
    /// The page that is there came of a form.
    posted: bool,
    /// The frames of the page, itself among them.
    frames: HashMap<String, Part>,
    /// The sessions of those that run elsewhere.
    sessions: HashMap<String, Elsewhere>,
    windows: HashMap<String, Window>,
    /// When the history is asked for again, and how often it was.
    swaps: Option<(Instant, u32)>,
    /// Where the list is that was shown last.
    list: Option<World>,
    /// The frame that told of the pointer's shape last.
    pointed: String,
    /// The buttons that are down in the page.
    down: u8,
    /// Since when a click or a key of an agent is under way, and the tag of the
    /// script that asked for it.
    hands: Option<(Instant, u64)>,
    /// What the person did meanwhile, which comes after it in its order.
    theirs: VecDeque<Msg>,
    /// The button NyX holds down for a drag.
    grab: Option<drag::Grab>,
    /// How often the person took over: what began before that is not gone on
    /// with.
    halts: u64,
    history: Vec<i64>,
    at: usize,
    asked: HashMap<u64, Asked>,
    downloads: HashMap<String, Download>,
    /// When the documents asked for last were, by address.
    since: VecDeque<(String, Instant)>,
    loads: Loads,
    /// The numbers of the loads on their way, and the session each is told of in.
    numbers: HashMap<String, (String, u64)>,
    /// What was wrong with the certificates of late, by the address asked for.
    certificates: HashMap<String, String>,
    /// How many clicks on links of other programs were told of since somebody
    /// last clicked or typed: a script can make as many as it likes.
    strays: u32,
    /// When the person last clicked for a tab, with the command key or the middle
    /// button, and whether that is to be in front.
    tabbed: Option<(Instant, bool)>,
    size: (f64, f64),
    zoom: f64,
    ads: bool,
    search: u64,
}

/// A tab as the app holds it. The page is closed when it is let go.
pub struct Handle {
    pub tx: Sender<Msg>,
    pub state: Arc<Mutex<State>>,
    pub dead: Arc<Mutex<bool>>,
    pub progress: Progress,
    pub live: Arc<Live>,
}

impl Drop for Handle {
    fn drop(&mut self) {
        self.live.end();
        let _ = self.tx.send(Msg::End);
    }
}

/// A tab for pane `pane`, whose page is in `context`, or in the profile when
/// there is none. Chrome is asked for a page only once one is to load.
/// `out` is called from other threads, and must be quick.
pub fn start(engine: Engine, context: Option<Arc<Context>>, pane: u64, out: impl Fn(Told) + Send + Sync + 'static) -> std::io::Result<Handle> {
    let (tx, rx) = mpsc::channel();
    let out: Out = Arc::new(out);
    let pictures = out.clone();
    let changes = out.clone();
    let moved = move |tag, moved| changes(Told::Event(Event::Moved { pane, tag, moved }));
    let again = Mutex::new(tx.clone());
    let shrunk = move || drop(lock(&again).send(Msg::Shrunk));
    let live = Live::start(move || pictures(Told::Picture), moved, shrunk)?;
    let (state, dead, progress) = (Arc::default(), Arc::default(), Progress::default());
    let mut tab = Tab {
        pane,
        engine,
        tx: tx.clone(),
        out,
        state: Arc::clone(&state),
        dead: Arc::clone(&dead),
        progress: progress.clone(),
        live: live.clone(),
        page: None,
        pages: 0,
        context,
        hearing: Vec::new(),
        worlds: HashMap::new(),
        held: Vec::new(),
        after: None,
        going: None,
        posted: false,
        frames: HashMap::new(),
        sessions: HashMap::new(),
        windows: HashMap::new(),
        swaps: None,
        list: None,
        pointed: String::new(),
        down: 0,
        hands: None,
        theirs: VecDeque::new(),
        grab: None,
        halts: 0,
        history: Vec::new(),
        at: 0,
        asked: HashMap::new(),
        downloads: HashMap::new(),
        since: VecDeque::new(),
        loads: Loads::default(),
        numbers: HashMap::new(),
        certificates: HashMap::new(),
        tabbed: None,
        strays: 0,
        size: (800.0, 600.0),
        zoom: 1.0,
        ads: false,
        search: 0,
    };
    std::thread::Builder::new().name(format!("nyx-chrome-{pane}")).spawn(move || tab.run(rx))?;
    Ok(Handle { tx, state, dead, progress, live })
}

/// `tell` with what is heard of a page. That it opens a window is noted at
/// once: the window itself is told of right after, elsewhere.
fn heard_in(page: &Opened, tell: impl Fn(nyx_sight::cdp::Event) + Send + Sync + 'static) -> impl Fn(nyx_sight::cdp::Event) + Send + Sync + 'static {
    let (windows, target) = (page.running.windows().clone(), page.page.target().to_string());
    move |event| {
        if event.method != "Page.windowOpen" {
            return tell(event);
        }
        if let Some(url) = event.params::<Value>().ok().and_then(|p| p["url"].as_str().map(String::from)) {
            windows.opens(&target, url);
        }
    }
}

/// What Chrome's name for an error means.
fn failure(reason: &str) -> Failure {
    match reason.trim_start_matches("net::") {
        "NameNotResolved" | "ERR_NAME_NOT_RESOLVED" => Failure::HostNotFound,
        "ConnectionRefused" | "ERR_CONNECTION_REFUSED" => Failure::Refused,
        "InternetDisconnected" | "ERR_INTERNET_DISCONNECTED" => Failure::Offline,
        "TimedOut" | "ERR_TIMED_OUT" | "ERR_CONNECTION_TIMED_OUT" => Failure::Other("The server did not answer in time".into()),
        "ConnectionReset" | "ConnectionClosed" | "ConnectionAborted" | "ConnectionFailed" | "ERR_EMPTY_RESPONSE" => {
            Failure::Other("The server closed the connection".into())
        }
        "AddressUnreachable" => Failure::Other("The server cannot be reached".into()),
        "BlockedByResponse" | "BlockedByClient" => Failure::Other("The site does not let this page load".into()),
        "ERR_UNSAFE_PORT" => Failure::Other("Pages may not use this port".into()),
        error if error.starts_with("ERR_CERT") => Failure::Certificate(format!("The site’s certificate is not trusted ({error})")),
        error if error.starts_with("ERR_") => Failure::Other(format!("Chrome could not load the page ({error})")),
        _ => Failure::Other("Chrome could not load the page".into()),
    }
}

/// `url` without its fragment, which nobody is asked for.
fn plain(url: &str) -> &str {
    url.split_once('#').map_or(url, |(plain, _)| plain)
}

/// Whether a document may come from `url`: only from the web.
fn may_load(url: &str) -> bool {
    matches!(browser::url_scheme(url).as_str(), "http" | "https")
}

/// The same for what never asks a server: what the page made itself.
fn is_made(url: &str) -> bool {
    matches!(browser::url_scheme(url).as_str(), "about" | "blob" | "data" | "javascript")
}

/// Where a redirect with these headers goes, from `url`.
fn redirect(url: &str, headers: &Value) -> Option<String> {
    let header = headers.as_array()?.iter().find(|h| h["name"].as_str().is_some_and(|n| n.eq_ignore_ascii_case("location")))?;
    let to = header["value"].as_str()?.trim();
    // One without a scheme stays on the web, whatever it says.
    let scheme = to.split_once(':').map(|(s, _)| s).filter(|s| s.starts_with(|c: char| c.is_ascii_alphabetic()));
    let named = scheme.is_some_and(|s| s.bytes().all(|b| b.is_ascii_alphanumeric() || b"+-.".contains(&b)));
    Some(if named { to.to_string() } else { url.to_string() })
}

/// What a load of this type is waited for as (see `browser::Fetched`).
fn fetched(kind: &str) -> Option<Fetched> {
    match kind {
        "Image" | "Font" => Some(Fetched::Picture),
        "XHR" | "Fetch" | "Script" | "Stylesheet" => Some(Fetched::Data),
        _ => None,
    }
}

fn next_load() -> u64 {
    static LAST: AtomicU64 = AtomicU64::new(1);
    LAST.fetch_add(1, Ordering::Relaxed)
}

/// Puts the file at `from` where `to` says, which nothing may have yet: what
/// is there is never written over.
fn put(from: &Path, to: &Path) -> std::io::Result<()> {
    match std::fs::hard_link(from, to) {
        Ok(()) => {}
        Err(e) if e.kind() == ErrorKind::AlreadyExists => return Err(e),
        // Another disk, or one that has no links.
        Err(_) => {
            let mut file = std::fs::File::create_new(to)?;
            let copied = std::fs::File::open(from).and_then(|mut from| std::io::copy(&mut from, &mut file));
            if let Err(e) = copied {
                let _ = std::fs::remove_file(to);
                return Err(e);
            }
        }
    }
    let _ = std::fs::remove_file(from);
    Ok(())
}

impl Tab {
    fn run(&mut self, rx: Receiver<Msg>) {
        let mut next = None;
        loop {
            let msg = match next.take() {
                Some(msg) => msg,
                None => match self.windows.values().map(|w| w.until).chain(self.swaps.map(|(at, _)| at)).chain(self.loads.next()).chain(self.lets_theirs()).chain(self.drag_ends()).min() {
                    None => match rx.recv() {
                        Ok(msg) => msg,
                        Err(_) => return,
                    },
                    Some(at) => match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                        Ok(msg) => msg,
                        Err(RecvTimeoutError::Timeout) => {
                            self.close_windows();
                            if self.drag_ends().is_some_and(|at| at <= Instant::now()) {
                                self.calls_off(|_| {});
                            }
                            if self.lets_theirs().is_some_and(|at| at <= Instant::now()) {
                                self.catch_up();
                            }
                            if self.loads.next().is_some_and(|at| at <= Instant::now()) {
                                self.fetches();
                            }
                            if let Some((_, times)) = self.swaps.take_if(|(at, _)| *at <= Instant::now()) {
                                self.place(false, times);
                            }
                            continue;
                        }
                        Err(RecvTimeoutError::Disconnected) => return,
                    },
                },
            };
            // Of moves that wait in line only the last says where the
            // pointer is.
            if matches!(msg, Msg::Input(Input::Move { .. })) {
                next = rx.try_recv().ok();
                if matches!(next, Some(Msg::Input(Input::Move { .. }))) {
                    continue;
                }
            }
            match msg {
                Msg::End => return self.end(&rx),
                Msg::Heard(page, _) | Msg::Then(page, _) | Msg::Gone(page) if page != self.pages => {}
                Msg::Heard(_, event) => self.heard(&event),
                Msg::Then(_, then) => then(self),
                Msg::Gone(_) => self.gone(if self.context.is_some() { STOPPED_APART } else { STOPPED }),
                msg => self.wants(msg),
            }
        }
    }

    fn end(&mut self, rx: &Receiver<Msg>) {
        // The list of downloads outlives the pane.
        for id in self.lets_go() {
            (self.out)(Told::Event(Event::DownloadFailed { pane: self.pane, id, why: FROM_GONE.into() }));
        }
        self.live.show(None);
        self.hearing.clear();
        self.page = None;
        // Its windows are told to nobody from here on.
        for msg in rx.try_iter() {
            if let Msg::Window { target, .. } = msg {
                self.engine.closes(&target);
            }
        }
    }

    /// Closes the windows the page opened, and breaks off its downloads: which.
    fn lets_go(&mut self) -> Vec<u64> {
        for (_, window) in std::mem::take(&mut self.windows) {
            self.root("Target.closeTarget", json!({"targetId": window.target}));
        }
        let downloads: Vec<(String, u64)> = self.downloads.iter().map(|(guid, d)| (guid.clone(), d.id)).collect();
        downloads.iter().for_each(|(guid, _)| self.drop_download(guid));
        downloads.into_iter().map(|(_, id)| id).collect()
    }

    fn tell(&mut self, event: Event) {
        match &mut self.after {
            Some(after) => after.push(event),
            None => (self.out)(Told::Event(event)),
        }
    }

    fn changed(&mut self) {
        let fetching = self.loads.now(Instant::now());
        lock(&self.state).fetching = fetching;
        self.tell(Event::Changed(self.pane));
    }

    fn state<T>(&self, f: impl FnOnce(&mut State) -> T) -> T {
        f(&mut lock(&self.state))
    }

    /// The target of the page, which is also the name of its main frame.
    fn target(&self) -> &str {
        self.page.as_ref().map_or("", |p| p.page.target())
    }

    fn shown(&self) -> String {
        self.state(|s| s.shown.clone())
    }

    /// Asks Chrome for `method` of the page; nothing waits for it.
    fn send(&self, method: &str, params: Value) {
        if let Some(page) = &self.page {
            let _ = page.page.send(method, params);
        }
    }

    fn send_to(&self, session: &str, method: &str, params: Value) {
        if let Some(page) = &self.page {
            let _ = page.running.connection().send(Some(session), method, params);
        }
    }

    fn root(&self, method: &str, params: Value) {
        if let Some(page) = &self.page {
            let _ = page.running.connection().send(None, method, params);
        }
    }

    /// The same, and `then` with what comes of it.
    fn ask(&self, session: Option<&str>, method: &'static str, params: Value, then: impl FnOnce(&mut Tab, Result<Value, String>) + Send + 'static) {
        let Some(page) = &self.page else { return };
        let (tx, number) = (self.tx.clone(), self.pages);
        page.running.connection().ask(Some(session.unwrap_or(page.page.session())), method, params, move |result| {
            let result = result.map_err(|e| e.to_string());
            let _ = tx.send(Msg::Then(number, Box::new(move |tab| then(tab, result))));
        });
    }

    /// Runs `script` in NyX's world of the page, once there is one.
    fn script(&mut self, script: String, gesture: bool, then: impl FnOnce(&mut Tab, Result<String, String>) + Send + 'static) {
        let params = json!({"expression": script, "userGesture": gesture, "returnByValue": true});
        if self.page.is_none() || self.held.len() >= MOST_HELD {
            return then(self, Err("there is no page".into()));
        }
        self.held.push((params, Box::new(then)));
        self.run_held();
    }

    fn run_held(&mut self) {
        let Some(world) = self.worlds.get(self.target()).cloned() else { return };
        for (params, then) in std::mem::take(&mut self.held) {
            self.run_in(&world, params, then);
        }
    }

    fn run_in(&self, (session, world): &World, mut params: Value, then: impl FnOnce(&mut Tab, Result<String, String>) + Send + 'static) {
        params["contextId"] = (*world).into();
        self.ask(Some(session), "Runtime.evaluate", params, move |tab, result| {
            let result = result.and_then(|r| match r.get("exceptionDetails") {
                Some(thrown) => Err(thrown["exception"]["description"].as_str().unwrap_or("the script failed").to_string()),
                None => Ok(r["result"]["value"].as_str().unwrap_or_default().to_string()),
            });
            then(tab, result);
        });
    }

    /// Runs `script` where the keys go: in `frame`, or in the one in it that
    /// has them when it says "frame". No other frame learns of it.
    fn at_keys(&self, frame: &str, deep: usize, script: String, then: impl FnOnce(&mut Tab, String) + Send + 'static) {
        let Some(world) = self.worlds.get(frame).cloned().filter(|_| deep < DEEPEST) else { return };
        let params = json!({"expression": script, "userGesture": true, "returnByValue": true});
        self.run_in(&world.clone(), params, move |tab, result| {
            let Ok(said) = result else { return };
            if said != "frame" {
                return then(tab, said);
            }
            let (session, id) = world;
            let inner = json!({"expression": "__nyxView.inner()", "contextId": id});
            let there = session.clone();
            tab.ask(Some(&session), "Runtime.evaluate", inner, move |tab, result| {
                let Some(object) = result.ok().and_then(|r| r["result"]["objectId"].as_str().map(String::from)) else { return };
                let params = json!({"objectId": object});
                tab.ask(Some(&there), "DOM.describeNode", params.clone(), move |tab, result| {
                    if let Some(frame) = result.ok().and_then(|r| r["node"]["frameId"].as_str().map(String::from)) {
                        tab.at_keys(&frame, deep + 1, script, then);
                    }
                });
                tab.send_to(&there, "Runtime.releaseObject", params);
            });
        });
    }

    /// Where the corner of `frame` is in the page, added to `at`: `then` hears
    /// of it once that is known.
    fn corner(&self, frame: &str, at: [f64; 2], deep: usize, then: impl FnOnce(&mut Tab, [f64; 2]) + Send + 'static) {
        let Some(parent) = self.frames.get(frame).and_then(|f| f.parent.clone()).filter(|_| deep < DEEPEST) else { return };
        // Chrome counts places from the corner of the first frame of a session.
        let Some(session) = self.frames.get(&parent).map(|f| f.session.clone()) else { return };
        let mut first = parent;
        for _ in 0..DEEPEST {
            let up = self.frames.get(&first).and_then(|f| f.parent.as_ref());
            let Some(up) = up.filter(|up| self.frames.get(*up).is_some_and(|f| f.session == session)) else { break };
            first = up.clone();
        }
        let there = session.clone();
        self.ask(Some(&session), "DOM.getFrameOwner", json!({"frameId": frame}), move |tab, result| {
            let Some(node) = result.ok().and_then(|r| r["backendNodeId"].as_i64()) else { return };
            tab.ask(Some(&there), "DOM.getBoxModel", json!({"backendNodeId": node}), move |tab, result| {
                let Ok(r) = result else { return };
                let part = |n: usize| r["model"]["content"][n].as_f64().unwrap_or(0.0);
                let at = [at[0] + part(0), at[1] + part(1)];
                if first == tab.target() { then(tab, at) } else { tab.corner(&first, at, deep + 1, then) }
            });
        });
    }

    /// The same, at once for what is in the page itself.
    fn placed(&mut self, frame: &str, then: impl FnOnce(&mut Tab, [f64; 2]) + Send + 'static) {
        if frame == self.target() { then(self, [0.0; 2]) } else { self.corner(frame, [0.0; 2], 0, then) }
    }

    /// A page of Chrome's, starting that if need be.
    fn open(&mut self) -> Result<(), String> {
        if self.page.is_some() {
            return Ok(());
        }
        self.pages += 1;
        let number = self.pages;
        self.sized();
        let opened = self.engine.open(self.viewport(), self.context.as_deref(), self.tx.clone())?;
        let (connection, session) = (opened.running.connection().clone(), opened.page.session().to_string());
        let hears = || Hears { page: number, tx: Mutex::new(self.tx.clone()) };
        let (own, all) = (hears(), hears());
        let own = heard_in(&opened, move |event| own.tell(event));
        self.hearing = vec![
            connection.watch(Some(&session), HEARS, own),
            connection.watch(None, HEARS_OF_ALL, move |event| all.tell(event)),
        ];
        self.frames = HashMap::from([(opened.page.target().to_string(), Part { session, ..Part::default() })]);
        self.page = Some(opened);
        *lock(&self.dead) = false;
        // What has to hold before anything loads is waited for: a page that
        // cannot be held to it is not used.
        let source = format!("{{\n{VIEW}\nif (window === window.top) {{\n{}\n}}\n}}", pagescript::SOURCE);
        let held = [
            ("Fetch.enable", json!({"patterns": [
                {"resourceType": "Document", "requestStage": "Request"},
                {"resourceType": "Document", "requestStage": "Response"},
            ], "handleAuthRequests": true})),
            ("Page.setInterceptFileChooserDialog", json!({"enabled": true})),
            ("Security.enable", json!({})),
            ("Security.setOverrideCertificateErrors", json!({"override": true})),
            ("Target.setAutoAttach", json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true})),
            ("Runtime.addBinding", json!({"name": "__nyxTells", "executionContextName": WORLD})),
            ("Page.addScriptToEvaluateOnNewDocument", json!({"source": source, "worldName": WORLD})),
            ("Inspector.enable", json!({})),
            ("Network.enable", json!({})),
            ("Runtime.enable", json!({})),
        ];
        let failed = self.page.as_ref().and_then(|page| {
            held.into_iter().find_map(|(method, params)| page.page.call(method, params).err())
        });
        if let Some(e) = failed {
            self.lose();
            return Err(format!("Chrome opened no page: {e}"));
        }
        self.set_ads();
        if let Some(page) = &self.page {
            self.live.show(Some(page.page.clone()));
        }
        Ok(())
    }

    /// Lets go of the page and of all that is known of it.
    fn lose(&mut self) {
        let why = if self.page.as_ref().is_some_and(|p| !p.running.connection().is_closed()) { FROM_GONE } else { "Chrome stopped" };
        let downloads = self.lets_go();
        self.live.show(None);
        self.hearing.clear();
        self.page = None;
        // What is still told of it is of no page any more.
        self.pages += 1;
        self.worlds.clear();
        self.list = None;
        self.down = 0;
        self.hands = None;
        self.grab = None;
        self.theirs.clear();
        self.going = None;
        self.posted = false;
        self.frames.clear();
        self.sessions.clear();
        self.swaps = None;
        self.history.clear();
        self.at = 0;
        self.since.clear();
        self.loads = Loads::default();
        self.numbers.clear();
        self.certificates.clear();
        self.tabbed = None;
        self.strays = 0;
        let after = self.after.take().unwrap_or_default();
        for event in after {
            self.tell(event);
        }
        for (_, then) in std::mem::take(&mut self.held) {
            then(self, Err("there is no page".into()));
        }
        let asked: Vec<u64> = self.asked.drain().map(|(id, _)| id).collect();
        for id in asked {
            self.tell(Event::Withdrawn { pane: self.pane, id });
        }
        for id in downloads {
            self.tell(Event::DownloadFailed { pane: self.pane, id, why: why.into() });
        }
    }

    /// The page is gone, and nobody wanted that.
    fn gone(&mut self, why: &str) {
        if self.page.is_none() {
            return;
        }
        *lock(&self.dead) = true;
        let url = self.state(|s| {
            let url = if s.url.is_empty() { s.shown.clone() } else { s.url.clone() };
            *s = State { url: url.clone(), title: std::mem::take(&mut s.title), ..State::default() };
            url
        });
        self.lose();
        self.failed(url, Failure::Other(why.into()));
    }

    fn failed(&mut self, url: String, failure: Failure) {
        self.rests();
        self.tell(Event::Failed { pane: self.pane, url, failure });
    }

    /// No navigation is under way any more.
    fn rests(&mut self) {
        self.going = None;
        let shown = self.shown();
        self.state(|s| {
            s.loading = false;
            s.leaving = false;
            s.progress = 1.0;
            if !shown.is_empty() {
                s.url = shown;
            }
        });
        self.changed();
    }

    /// The page goes to `url`; that is told of as `leaving` until it is there.
    fn goes(&mut self, going: Going) {
        let (ours, url) = (going.ours, going.url.clone());
        self.going = Some(going);
        self.state(|s| {
            s.loading = true;
            s.leaving = true;
            s.progress = 0.1;
            // A page does not get to name the site before it is there.
            if ours {
                s.url = url;
            }
        });
        self.changed();
    }

    fn wants(&mut self, msg: Msg) {
        match msg {
            Msg::Load { url, made } => self.load(url, made),
            Msg::Back => self.travel(self.at.checked_sub(1)),
            Msg::Forward => self.travel(Some(self.at + 1)),
            Msg::Reload => self.reload(),
            Msg::Stop => {
                self.send("Page.stopLoading", json!({}));
                self.rests();
            }
            Msg::Eval { tag, script, gesture } => {
                let halts = self.halts;
                if gesture {
                    self.strays = 0;
                }
                self.script(script, gesture, move |tab, result| tab.goes_on(tag, gesture, halts, None, result));
            }
            Msg::Halt => self.halts += 1,
            Msg::Shot { tag } => self.shot(tag),
            Msg::Size { width, height } => {
                if self.size != (width, height) {
                    self.size = (width, height);
                    self.resize();
                }
            }
            Msg::Shrunk => self.resize(),
            Msg::Zoom(zoom) => {
                if self.zoom != zoom {
                    self.zoom = zoom;
                    self.resize();
                }
            }
            Msg::Find { text, forward } => self.find(text, forward),
            Msg::FindClear => {
                self.search += 1;
                self.script(browser::DESELECT.into(), false, |_, _| {});
            }
            Msg::Source { tag } => {
                self.script(browser::source_script(), false, move |tab, result| tab.tell(Event::Evaluated { pane: tab.pane, tag, result }));
            }
            Msg::Ads(on) => {
                if self.ads != on {
                    self.ads = on;
                    self.set_ads();
                }
            }
            // The mouse is NyX's for the moment of a click, or of a drag.
            Msg::Input(_) | Msg::Copy { .. } | Msg::Paste(_) | Msg::Choose(_) => {
                self.theirs.push_back(msg);
                if self.grab.is_none() && self.hands.is_none_or(|(since, _)| since.elapsed() > HANDS) {
                    self.catch_up();
                }
            }
            Msg::DialogAnswer { id, answer } => {
                if let Some(Asked::Dialog { session }) = self.asked.remove(&id) {
                    let text = if let Answer::Text(text) = &answer { text.as_str() } else { "" };
                    self.send_to(&session, "Page.handleJavaScriptDialog", json!({"accept": answer != Answer::Cancel, "promptText": text}));
                }
            }
            Msg::FilesAnswer { id, files } => {
                if let Some(Asked::Files { session, node, many }) = self.asked.remove(&id)
                    && !files.is_empty()
                {
                    let files = if many { &files[..] } else { &files[..1] };
                    self.send_to(&session, "DOM.setFileInputFiles", json!({"files": files, "backendNodeId": node}));
                }
            }
            Msg::DownloadTo { id, path } => {
                let Some((guid, download)) = self.downloads.iter_mut().find(|(_, d)| d.id == id) else { return };
                download.to = Some(path);
                if download.complete {
                    let guid = guid.clone();
                    self.put_download(&guid);
                }
            }
            Msg::DownloadCancel { id } => {
                let Some(guid) = self.downloads.iter().find(|(_, d)| d.id == id).map(|(guid, _)| guid.clone()) else { return };
                self.drop_download(&guid);
            }
            Msg::Window { of, target, session, url } => self.windowed(&of, target, session, url),
            Msg::Heard(..) | Msg::Then(..) | Msg::Gone(_) | Msg::End => {}
        }
    }

    fn load(&mut self, url: String, made: bool) {
        let made = made && browser::url_scheme(&url) == "blob";
        if !may_load(&url) && !made {
            return self.failed(url.clone(), Failure::Other(browser::not_opened(&url)));
        }
        if made {
            // Only the page that made it can go there.
            return self.script(format!("location.href = {}; ''", Value::from(url)), false, |_, _| {});
        }
        self.goes(Going { url: url.clone(), loader: String::new(), ours: true, again: false, posts: false, since: Instant::now() });
        if let Err(why) = self.open() {
            return self.failed(url, Failure::Other(why));
        }
        let to = url.clone();
        self.ask(None, "Page.navigate", json!({"url": url}), move |tab, result| {
            let own = tab.going.as_ref().is_some_and(|g| g.ours && g.url == to);
            match result {
                Err(why) if own => tab.failed(to, Failure::Other(why)),
                Ok(r) if own => match r["errorText"].as_str() {
                    // Told where it was stopped, or the page was not left.
                    Some("net::ERR_ABORTED") => tab.rests(),
                    Some(error) => tab.failed(to, failure(error)),
                    // A part of the page that is there: nothing loads.
                    None if r["loaderId"].is_null() => tab.rests(),
                    None => {}
                },
                _ => {}
            }
        });
    }

    fn travel(&mut self, to: Option<usize>) {
        let Some((at, entry)) = to.and_then(|at| Some((at, *self.history.get(at)?))) else { return };
        if at < self.first() {
            return;
        }
        self.send("Page.navigateToHistoryEntry", json!({"entryId": entry}));
    }

    fn reload(&mut self) {
        if self.page.is_none() {
            let url = self.state(|s| s.url.clone());
            return self.load(url, false);
        }
        if self.posted {
            return self.tell(Event::Kept { pane: self.pane, why: NOT_AGAIN.into() });
        }
        self.send("Page.reload", json!({}));
    }

    fn shot(&mut self, tag: u64) {
        let pane = self.pane;
        if self.page.is_none() {
            return self.tell(Event::Shot { pane, tag, taken: None });
        }
        // The file gets larger for that, but is there sooner.
        self.ask(None, "Page.captureScreenshot", json!({"format": "png", "optimizeForSpeed": true}), move |tab, result| {
            let taken = result.ok().and_then(|r| {
                let mut png = Vec::new();
                base64::decode(r["data"].as_str()?.as_bytes(), &mut png).ok()?;
                Some(Taken::Png(Arc::new(png)))
            });
            tab.tell(Event::Shot { pane, tag, taken });
        });
    }

    fn viewport(&self) -> Viewport {
        let css = |points: f64| (points / self.zoom).round().clamp(1.0, 10_000.0) as u32;
        Viewport { width: css(self.size.0), height: css(self.size.1), scale: SCALE * self.zoom }
    }

    /// Pictures of the size the page is given are to be shown from now on.
    fn sized(&self) {
        let v = self.viewport();
        let pixels = |css: u32| (f64::from(css) * v.scale).round() as u32;
        self.live.sized(pixels(v.width), pixels(v.height));
    }

    fn resize(&self) {
        self.sized();
        let v = self.viewport();
        let params = json!({"width": v.width, "height": v.height, "deviceScaleFactor": v.scale, "mobile": false});
        self.send("Emulation.setDeviceMetricsOverride", params);
    }

    /// What is on the list of ad hosts does not load, but for the page of
    /// such a host itself, which somebody wants to see.
    fn set_ads(&self) {
        let blocked = self.blocked();
        self.send("Network.setBlockedURLs", blocked.clone());
        for session in self.sessions.keys() {
            self.send_to(session, "Network.setBlockedURLs", blocked.clone());
        }
    }

    fn blocked(&self) -> Value {
        let own = self.going.as_ref().map(|g| g.url.clone()).unwrap_or_else(|| self.shown());
        let own = browser::host_of(&own).unwrap_or_default();
        let hosts = if self.ads { crate::adblock::hosts(crate::adblock::HOSTS) } else { Vec::new() };
        let urls: Vec<String> = hosts
            .iter()
            .filter(|h| !browser::same_site(&own, h))
            .flat_map(|h| [format!("*://{h}/*"), format!("*://*.{h}/*")])
            .collect();
        json!({"urls": urls})
    }

    fn find(&mut self, text: String, forward: bool) {
        self.search += 1;
        let search = self.search;
        let script = format!("__nyxView.find({}, {})", Value::from(text.as_str()), !forward);
        self.script(script, false, move |tab, found| {
            let matched = found.is_ok_and(|found| found == "true");
            tab.script(browser::count_script(&text), false, move |tab, counted| {
                if tab.search == search {
                    let (at, count) = browser::matches_of(counted, matched);
                    tab.tell(Event::Found { pane: tab.pane, text, matched, at, count });
                }
            });
        });
    }

    /// Has the page get a click or a key, after which Chrome would let it hand
    /// something to another program (see `Running::hands_nothing_on`).
    fn acts(&self, method: &'static str, params: Value) {
        self.ask(None, method, params, |tab, _| tab.nothing());
        self.nothing();
    }

    /// A script of NyX's answered: with what is to be done with a real mouse
    /// or keyboard before it goes on, or for good.
    /// That is in the same `world`: another page knows nothing of it. `halts`:
    /// how many there were when it began.
    fn goes_on(&mut self, tag: u64, gesture: bool, halts: u64, world: Option<World>, result: Result<String, String>) {
        let handed = result.as_deref().ok().filter(|json| json.starts_with("{\"hand\":")).map(serde_json::from_str::<Handed>);
        // Many a script only looks, or belongs to another step.
        let has = self.hands.is_some_and(|(_, of)| of == tag);
        let over = halts != self.halts || !matches!(handed, Some(Ok(_)));
        if over && self.grab.as_ref().is_some_and(|grab| grab.tag == tag) {
            return self.calls_off(move |tab| tab.goes_on(tag, gesture, halts, world, result));
        }
        match handed {
            Some(_) if halts != self.halts => {
                self.lets_go_of(tag);
                self.tell(Event::Evaluated { pane: self.pane, tag, result: Ok(json!({"error": TAKEN}).to_string()) });
            }
            Some(Ok(handed)) if self.down != 0 && !has && handed.hand.iter().any(|h| matches!(h, Hand::Move(..))) => {
                self.tell(Event::Evaluated { pane: self.pane, tag, result: Ok(json!({"error": HELD}).to_string()) });
            }
            Some(Ok(handed)) => {
                let world = world.or_else(|| self.worlds.get(self.target()).cloned());
                let (comes, did) = (handed.hand.iter().all(Hand::comes), handed.did);
                if !has {
                    self.hands = Some((Instant::now(), tag));
                }
                self.hand(handed.hand.into(), halts, move |tab| {
                    let left = move |tab: &mut Tab, result: Result<String, String>| {
                        // Not one that was pressed: that may be why the page went.
                        let result = result.or_else(|e| if did { Ok(crate::pagescript::DONE.into()) } else if comes { Ok(json!({"error": LEFT}).to_string()) } else { Err(e) });
                        tab.goes_on(tag, gesture, halts, None, result);
                    };
                    if tab.halts != halts {
                        return left(tab, Ok(json!({"error": TAKEN}).to_string()));
                    }
                    let Some(world) = world else { return left(tab, Err("there is no page".into())) };
                    let params = json!({"expression": format!("__nyx.goOn({})", handed.n), "userGesture": gesture, "returnByValue": true});
                    let same = world.clone();
                    tab.run_in(&world, params, move |tab, result| match result {
                        Ok(json) => tab.goes_on(tag, gesture, halts, Some(same), Ok(json)),
                        Err(e) => left(tab, Err(e)),
                    });
                });
            }
            _ => {
                self.lets_go_of(tag);
                self.tell(Event::Evaluated { pane: self.pane, tag, result });
            }
        }
    }

    /// The step of the script `tag` is over, if it had the mouse.
    fn lets_go_of(&mut self, tag: u64) {
        if self.hands.take_if(|(_, of)| *of == tag).is_some() {
            self.catch_up();
        }
    }

    /// When what the person did waits no longer.
    fn lets_theirs(&self) -> Option<Instant> {
        let (since, _) = self.hands.filter(|_| !self.theirs.is_empty() && self.grab.is_none())?;
        Some(since + HANDS)
    }

    /// What the person did while NyX had the mouse. A script, as for ⌘V, goes
    /// another way to the page than clicks and keys, and could overtake them.
    fn catch_up(&mut self) {
        let mut last = None;
        while let Some(msg) = self.theirs.pop_front() {
            let script = !matches!(msg, Msg::Input(_));
            if last.is_some_and(|last| last || script)
                && let Some((session, world)) = self.worlds.get(self.target()).cloned()
            {
                self.theirs.push_front(msg);
                self.hands = Some((Instant::now(), PERSONS));
                let params = json!({"expression": FRAME, "contextId": world, "awaitPromise": true});
                return self.ask(Some(&session), "Runtime.evaluate", params, |tab, _| tab.lets_go_of(PERSONS));
            }
            self.does(msg);
            last = Some(script);
        }
    }

    fn does(&mut self, msg: Msg) {
        match msg {
            Msg::Input(input) => self.input(input),
            Msg::Copy { cut } => self.at_keys(self.target(), 0, format!("__nyxView.copy({cut})"), |tab, text| {
                if let Some(text) = text.strip_prefix('+').filter(|t| !t.is_empty()) {
                    (tab.out)(Told::Copied(text.to_string()));
                }
            }),
            Msg::Paste(text) => self.at_keys(self.target(), 0, format!("__nyxView.paste({})", Value::from(text)), |_, _| {}),
            Msg::Choose(row) => {
                if let Some(world) = self.list.take() {
                    self.run_in(&world, json!({"expression": format!("__nyxView.choose({row})"), "userGesture": true}), |_, _| {});
                }
            }
            _ => {}
        }
    }

    /// Does these one after another, each once the page is through with the one
    /// before it, and `then` goes on. Each is done once, whatever comes of it.
    /// Once the person took over only what is down is let go (see `Hand::ends`).
    fn hand(&mut self, mut hand: VecDeque<Hand>, halts: u64, then: impl FnOnce(&mut Tab) + Send + 'static) {
        loop {
            if self.halts != halts && !hand.front().is_some_and(Hand::ends) {
                hand.clear();
            }
            let Some(next) = hand.pop_front() else { return then(self) };
            let mouse = |kind: &str, x: f64, y: f64, down: u8, keys: u8, count: u8| json!({"type": kind, "x": x, "y": y, "button": if kind == "mouseMoved" { "none" } else { "left" }, "buttons": down, "modifiers": keys, "clickCount": count});
            // What is typed goes in one: each on its own takes a frame.
            let waits = hand.is_empty() || !matches!(next, Hand::Down(..) | Hand::Text(_) | Hand::Line);
            let (method, params) = match next {
                Hand::Move(x, y) => ("Input.dispatchMouseEvent", mouse("mouseMoved", x, y, 0, 0, 0)),
                Hand::Press(x, y, keys, count) => {
                    hand.push_front(Hand::Release(x, y, keys, count));
                    ("Input.dispatchMouseEvent", mouse("mousePressed", x, y, 1, keys, count))
                }
                Hand::Release(x, y, keys, count) => ("Input.dispatchMouseEvent", mouse("mouseReleased", x, y, 0, keys, count)),
                Hand::Grab(x, y) => {
                    let Some((_, tag)) = self.hands else { continue };
                    self.grabs(tag, (x, y));
                    return self.ask(None, "Input.setInterceptDrags", json!({"enabled": true}), move |tab, result| {
                        // Without that the button stays up.
                        if result.is_ok() {
                            hand.push_front(Hand::Hold(x, y));
                        }
                        tab.hand(hand, halts, then);
                    });
                }
                Hand::Hold(x, y) => {
                    let Some(order) = self.holds((x, y)) else { continue };
                    order
                }
                Hand::Drag(x, y) => {
                    let Some(order) = self.drags((x, y)) else { continue };
                    order
                }
                Hand::Lifted => {
                    if self.lifted() {
                        continue;
                    }
                    hand.push_front(Hand::Lifted);
                    hand.push_front(Hand::Frame);
                    continue;
                }
                Hand::Drop(x, y) => {
                    let ends = self.drops((x, y));
                    hand = ends.into_iter().chain(hand).collect();
                    continue;
                }
                Hand::Off => {
                    let ends = self.off();
                    hand = ends.into_iter().chain(hand).collect();
                    continue;
                }
                Hand::Back(x, y) => drag::back(x, y),
                Hand::Tell(x, y, kind, data) => drag::tell(x, y, kind, &data),
                Hand::Loose => ("Input.setInterceptDrags", json!({"enabled": false})),
                Hand::Key(name) => {
                    let Some(key) = keys::named(&name) else { continue };
                    hand.push_front(Hand::KeyUp(key.clone()));
                    ("Input.dispatchKeyEvent", key_params(&key, true))
                }
                Hand::KeyUp(key) => ("Input.dispatchKeyEvent", key_params(&key, false)),
                Hand::Down(key, code, number) => ("Input.dispatchKeyEvent", key_params(&keys::typed(key, &code, number), true)),
                Hand::Up(key, code, number) => ("Input.dispatchKeyEvent", key_params(&keys::typed(key, &code, number), false)),
                Hand::Line => ("Input.dispatchKeyEvent", key_params(&keys::line(), true)),
                Hand::Text(text) => ("Input.insertText", json!({"text": text})),
                Hand::Frame => {
                    let Some((session, world)) = self.worlds.get(self.target()).cloned() else { continue };
                    return self.ask(Some(&session), "Runtime.evaluate", json!({"expression": FRAME, "contextId": world, "awaitPromise": true}), move |tab, _| tab.hand(hand, halts, then));
                }
            };
            if !waits {
                self.acts(method, params);
                continue;
            }
            self.ask(None, method, params, move |tab, _| {
                tab.nothing();
                tab.hand(hand, halts, then);
            });
            return self.nothing();
        }
    }

    fn nothing(&self) {
        if let Some(page) = &self.page {
            page.running.hands_nothing_on();
        }
    }

    fn input(&mut self, input: Input) {
        let zoom = self.zoom;
        let mouse = |kind: &str, x: f64, y: f64, mods: Mods| json!({"type": kind, "x": x / zoom, "y": y / zoom, "modifiers": mods.bits()});
        match input {
            Input::Move { x, y, held, mods } => {
                let mut params = mouse("mouseMoved", x, y, mods);
                params["button"] = held.name().into();
                params["buttons"] = (held.bit() | self.down).into();
                self.send("Input.dispatchMouseEvent", params);
            }
            Input::Press { x, y, button, clicks, mods } | Input::Release { x, y, button, clicks, mods } => {
                let down = matches!(input, Input::Press { .. });
                let mut params = mouse(if down { "mousePressed" } else { "mouseReleased" }, x, y, mods);
                params["button"] = button.name().into();
                self.down = if down { self.down | button.bit() } else { self.down & !button.bit() };
                params["buttons"] = self.down.into();
                params["clickCount"] = clicks.into();
                self.strays = 0;
                self.tabbed = (button == Button::Middle || (button == Button::Left && mods.cmd)).then(|| (Instant::now(), mods.shift));
                if down { self.acts("Input.dispatchMouseEvent", params) } else { self.send("Input.dispatchMouseEvent", params) }
            }
            Input::Wheel { x, y, dx, dy, mods } => {
                let mut params = mouse("mouseWheel", x, y, mods);
                params["deltaX"] = (-dx / zoom).into();
                params["deltaY"] = (-dy / zoom).into();
                self.send("Input.dispatchMouseEvent", params);
            }
            Input::Key(key) => {
                self.strays = 0;
                self.acts("Input.dispatchKeyEvent", key_params(&key, true));
            }
            Input::KeyUp(key) => self.send("Input.dispatchKeyEvent", key_params(&key, false)),
            Input::Compose { text, from, to } => {
                self.send("Input.imeSetComposition", json!({"text": text, "selectionStart": from, "selectionEnd": to}));
            }
            Input::Text(text) => self.send("Input.insertText", json!({"text": text})),
        }
    }

    /// Where the history of the pane begins: before it is the empty page each
    /// page of Chrome's starts with.
    fn first(&self) -> usize {
        1.min(self.history.len().saturating_sub(1))
    }

    /// Asks where in its history the page is. What is told of the page from now
    /// on waits for that: a new page and its place belong together.
    fn place(&mut self, holds: bool, times: u32) {
        if holds {
            self.after.get_or_insert_default();
        }
        self.ask(None, "Page.getNavigationHistory", json!({}), move |tab, result| {
            if result.as_ref().is_err_and(|why| why.contains("Not attached")) && times < MOST_SWAPS {
                tab.swaps = Some((Instant::now() + SWAPS, times + 1));
                return;
            }
            if let Ok(r) = result {
                let entries = r["entries"].as_array().map(Vec::as_slice).unwrap_or_default();
                tab.history = entries.iter().filter_map(|e| e["id"].as_i64()).collect();
                tab.at = r["currentIndex"].as_u64().unwrap_or(0) as usize;
                let (at, first, last) = (tab.at, tab.first(), tab.history.len());
                tab.state(|s| {
                    s.behind = at.saturating_sub(first);
                    s.can_back = s.behind > 0;
                    s.can_forward = at + 1 < last;
                });
            }
            for event in tab.after.take().unwrap_or_default() {
                tab.tell(event);
            }
            tab.changed();
        });
    }

    /// The page's title, which Chrome gives an address when it has none.
    fn title(&mut self) {
        self.script("document.title".into(), false, |tab, title| {
            let title = title.unwrap_or_default();
            if tab.state(|s| std::mem::replace(&mut s.title, title.clone())) != title {
                tab.changed();
            }
        });
    }

    fn heard(&mut self, event: &nyx_sight::cdp::Event) {
        let Ok(p) = event.params::<Value>() else { return };
        let text = |key: &str| p[key].as_str().unwrap_or_default().to_string();
        let main = p["frameId"].as_str() == Some(self.target());
        let session = event.session().unwrap_or_default();
        let own = self.page.as_ref().is_some_and(|page| page.page.session() == session);
        match event.method {
            "Fetch.requestPaused" => self.paused(&session, &p),
            "Input.dragIntercepted" => self.intercepted(&p["data"]),
            "Fetch.authRequired" => {
                self.send_to(&session, "Fetch.continueWithAuth", json!({"requestId": p["requestId"], "authChallengeResponse": {"response": "CancelAuth"}}));
            }
            "Security.certificateError" => {
                // A picture and a frame have theirs as well.
                if self.certificates.len() >= MOST_ASKED {
                    self.certificates.clear();
                }
                self.certificates.insert(plain(&text("requestURL")).into(), text("errorType"));
                self.send("Security.handleCertificateError", json!({"eventId": p["eventId"], "action": "cancel"}));
            }
            "Page.frameStartedNavigating" if main => {
                let (url, kind) = (text("url"), text("navigationType"));
                if kind == "sameDocument" || kind == "historySameDocument" {
                    return;
                }
                if !may_load(&url) && !is_made(&url) {
                    self.send("Page.stopLoading", json!({}));
                    return self.tell(Event::Refused { pane: self.pane, why: browser::not_opened(&url), url });
                }
                let ours = self.going.as_ref().is_some_and(|g| g.ours && g.url == url && g.loader.is_empty());
                let again = !matches!(kind.as_str(), "differentDocument" | "");
                self.goes(Going { url, loader: text("loaderId"), ours, again, posts: false, since: event.received });
            }
            "Page.frameNavigated" => self.navigated(session, &p["frame"]),
            // One Chrome opens a page for, which is nobody's and is closed again.
            "Page.frameRequestedNavigation" if p["disposition"] == "newTab" => {
                let Some((_, front)) = self.tabbed.take().filter(|(at, _)| event.received.saturating_duration_since(*at) < ASKS_TAB) else { return };
                let url = text("url");
                self.tell(if may_load(&url) {
                    Event::NewTab { pane: self.pane, url, front, asked: true }
                } else {
                    Event::Refused { pane: self.pane, why: browser::not_opened(&url), url }
                });
            }
            "Page.navigatedWithinDocument" => {
                self.frames.entry(text("frameId")).or_default().url = text("url");
                if main {
                    let url = text("url");
                    self.state(|s| {
                        s.url.clone_from(&url);
                        s.shown = url;
                    });
                    self.place(false, 0);
                }
            }
            "Page.frameStoppedLoading" if main => {
                // A file, or an answer without a page: the old one stays.
                if self.going.is_some() {
                    self.rests();
                }
            }
            "Page.domContentEventFired" if own => {
                self.state(|s| s.progress = 0.8);
                self.title();
                self.tell(Event::Ready { pane: self.pane, since: event.received });
            }
            "Page.loadEventFired" if own => {
                if self.going.is_none() {
                    self.state(|s| {
                        s.loading = false;
                        s.progress = 1.0;
                    });
                }
                self.title();
                self.changed();
                self.tell(Event::Finished(self.pane));
            }
            "Page.frameAttached" => {
                let part = self.frames.entry(text("frameId")).or_default();
                part.parent = Some(text("parentFrameId"));
                part.session = session;
            }
            "Page.frameDetached" if p["reason"] != "swap" => {
                self.frames.remove(p["frameId"].as_str().unwrap_or_default());
                self.worlds.remove(p["frameId"].as_str().unwrap_or_default());
            }
            "Page.fileChooserOpened" => self.chooses(session, &p),
            "Page.javascriptDialogOpening" => {
                let kind = match p["type"].as_str() {
                    Some("alert") => Dialog::Alert,
                    Some("prompt") => Dialog::Prompt,
                    Some("beforeunload") => Dialog::Leave,
                    _ => Dialog::Confirm,
                };
                let id = browser::next_id();
                self.asked.insert(id, Asked::Dialog { session });
                let message = if kind == Dialog::Leave { browser::LEAVES.into() } else { text("message").chars().take(browser::MAX_MESSAGE).collect() };
                self.tell(Event::DialogAsked {
                    pane: self.pane,
                    id,
                    host: browser::host_of(&text("url")).unwrap_or_default(),
                    kind,
                    message,
                    default: text("defaultPrompt"),
                    ours: self.going.as_ref().is_some_and(|g| g.ours),
                });
            }
            "Page.javascriptDialogClosed" => {
                // Not by an answer: those are off the list.
                let ids: Vec<u64> = self.asked.iter().filter(|(_, a)| matches!(a, Asked::Dialog { .. })).map(|(&id, _)| id).collect();
                for id in ids {
                    self.asked.remove(&id);
                    self.tell(Event::Withdrawn { pane: self.pane, id });
                }
            }
            "Runtime.executionContextCreated" => {
                let context = &p["context"];
                let frame = context["auxData"]["frameId"].as_str().unwrap_or_default();
                if context["name"] == WORLD
                    && self.frames.contains_key(frame)
                    && let Some(id) = context["id"].as_i64()
                {
                    self.worlds.insert(frame.to_string(), (session, id));
                    if frame == self.target() {
                        self.run_held();
                    }
                }
            }
            "Runtime.executionContextDestroyed" => {
                let id = p["executionContextId"].as_i64();
                self.worlds.retain(|_, (of, world)| *of != session || Some(*world) != id);
            }
            "Runtime.executionContextsCleared" => self.worlds.retain(|_, (of, _)| *of != session),
            "Runtime.bindingCalled" => {
                let id = p["executionContextId"].as_i64();
                let frame = self.worlds.iter().find(|(_, (of, world))| *of == session && Some(*world) == id).map(|(frame, _)| frame.clone());
                if let Some(frame) = frame {
                    self.says(&frame, &text("payload"));
                }
            }
            "Network.requestWillBeSent" => {
                let id = text("requestId");
                if let Some(what) = fetched(&text("type"))
                    && !self.numbers.contains_key(&id)
                {
                    let number = next_load();
                    self.numbers.insert(id, (session, number));
                    let request = &p["request"];
                    let name = browser::load_name(request["method"].as_str().unwrap_or("GET"), request["url"].as_str().unwrap_or_default(), &self.shown());
                    self.loads.began(number, what, &name, false, event.received);
                    self.fetches();
                }
            }
            "Network.responseReceived" if browser::is_stream(p["response"]["mimeType"].as_str().unwrap_or_default()) => {
                if let Some((_, number)) = self.numbers.remove(p["requestId"].as_str().unwrap_or_default()) {
                    self.loads.streams(number);
                    self.fetches();
                }
            }
            "Network.responseReceived" if p["type"] == "Fetch" => {
                // One that says how long it is comes in one go.
                let headers = p["response"]["headers"].as_object();
                let known = headers.is_some_and(|h| h.keys().any(|name| name.eq_ignore_ascii_case("content-length")));
                if let Some((_, number)) = self.numbers.get(p["requestId"].as_str().unwrap_or_default()) {
                    self.loads.answered(*number, Some(if known { UNREAD } else { UNREAD_LONG }), event.received);
                }
            }
            "Network.dataReceived" => {
                if let Some((_, number)) = self.numbers.get(p["requestId"].as_str().unwrap_or_default()) {
                    self.loads.answered(*number, None, event.received);
                }
            }
            "Network.loadingFinished" | "Network.loadingFailed" => {
                let id = p["requestId"].as_str().unwrap_or_default();
                if let Some((_, number)) = self.numbers.remove(id) {
                    self.loads.ended(number, event.received);
                    self.fetches();
                }
            }
            "Target.attachedToTarget" => self.attached(session, &p),
            "Target.detachedFromTarget" => self.detached(text("sessionId")),
            // The page itself closed the window, before it said where it goes.
            "Target.targetDestroyed" if p["targetId"].as_str() != Some(self.target()) => self.windows.retain(|_, w| p["targetId"] != w.target),
            "Target.targetDestroyed" => self.gone(CLOSED),
            "Target.targetInfoChanged" if p["targetInfo"]["targetId"].as_str() == Some(self.target()) => self.title(),
            "Inspector.targetCrashed" if own => self.gone(CRASHED),
            "Browser.downloadWillBegin" => self.sends(&p),
            "Browser.downloadProgress" => self.receives(&p),
            _ => {}
        }
    }

    fn fetches(&mut self) {
        let fetching = self.loads.now(Instant::now());
        self.state(|s| s.fetching = fetching);
    }

    /// A document is asked for, or its server answered: whether that goes on.
    fn paused(&mut self, session: &str, p: &Value) {
        let id = p["requestId"].clone();
        let url = p["request"]["url"].as_str().unwrap_or_default().to_string();
        let method = p["request"]["method"].as_str().unwrap_or("GET").to_string();
        let stop = |tab: &Tab, reason: &str| tab.send_to(session, "Fetch.failRequest", json!({"requestId": id, "errorReason": reason}));
        if let Some(window) = self.windows.remove(session) {
            stop(self, "Aborted");
            self.root("Target.closeTarget", json!({"targetId": window.target}));
            return self.tell(browser::window_wanted(self.pane, url, &method, true));
        }
        let main = p["frameId"].as_str() == Some(self.target());
        if let Some(reason) = p["responseErrorReason"].as_str() {
            // The page that is there stays: Chrome would put one of its own in
            // its place.
            stop(self, if main { "Aborted" } else { reason });
            // One that is declined for its certificate is only said to be aborted.
            let certificate = self.certificates.remove(plain(&url));
            if main && (certificate.is_some() || reason != "Aborted") {
                self.failed(url, failure(certificate.as_deref().unwrap_or(reason)));
            }
            return;
        }
        if let Some(status) = p["responseStatusCode"].as_u64() {
            let to = if (300..400).contains(&status) { redirect(&url, &p["responseHeaders"]) } else { None };
            if let Some(to) = to.filter(|to| !may_load(to)) {
                stop(self, "Aborted");
                if main {
                    self.rests();
                }
                return self.tell(Event::Refused { pane: self.pane, why: browser::not_opened(&to), url: to });
            }
            return self.send_to(session, "Fetch.continueResponse", json!({"requestId": id}));
        }
        if !may_load(&url) {
            stop(self, "Aborted");
            if main {
                self.rests();
            }
            return self.tell(Event::Refused { pane: self.pane, why: browser::not_opened(&url), url });
        }
        let posts = !method.eq_ignore_ascii_case("GET");
        if main && let Some(going) = &mut self.going {
            if posts && going.again {
                stop(self, "Aborted");
                self.rests();
                return self.tell(Event::Kept { pane: self.pane, why: NOT_AGAIN.into() });
            }
            // A redirect may ask for the next one without the form.
            going.posts = posts;
        }
        self.since.push_back((url, Instant::now()));
        if self.since.len() > MOST_ASKED {
            self.since.pop_front();
        }
        self.send_to(session, "Fetch.continueRequest", json!({"requestId": id}));
    }

    /// Another document is in a frame.
    fn navigated(&mut self, session: String, frame: &Value) {
        let id = frame["id"].as_str().unwrap_or_default().to_string();
        let url = format!("{}{}", frame["url"].as_str().unwrap_or_default(), frame["urlFragment"].as_str().unwrap_or_default());
        if id != self.target() {
            let parent = frame["parentId"].as_str().map(String::from);
            let part = self.frames.entry(id).or_default();
            *part = Part { url, parent: parent.or(part.parent.take()), session };
            return;
        }
        if let Some(lost) = frame["unreachableUrl"].as_str().filter(|u| !u.is_empty()) {
            let why = self.certificates.remove(plain(lost)).map_or_else(|| Failure::Other("Chrome could not load the page".into()), |e| failure(&e));
            return self.failed(lost.to_string(), why);
        }
        self.frames = HashMap::from([(id.clone(), Part { url: url.clone(), parent: None, session })]);
        self.worlds.retain(|frame, _| *frame == id);
        self.list = None;
        self.certificates.clear();
        let going = self.going.take();
        self.posted = going.is_some_and(|g| g.posts);
        self.loads = Loads::default();
        self.numbers.clear();
        self.state(|s| {
            *s = State {
                loading: true,
                progress: 0.5,
                secure: browser::url_scheme(&url) == "https",
                shown: url.clone(),
                url,
                behind: s.behind,
                can_back: s.can_back,
                can_forward: s.can_forward,
                ..State::default()
            };
        });
        self.set_ads();
        self.place(true, 0);
        self.tell(Event::Committed(self.pane));
    }

    /// NyX's script in `frame` says something.
    fn says(&mut self, frame: &str, payload: &str) {
        #[derive(Default, Deserialize)]
        #[serde(default)]
        struct Says {
            told: Option<String>,
            stray: Option<String>,
            shape: Option<String>,
            caret: Option<[f64; 4]>,
            list: Option<List>,
            titled: bool,
        }
        let Ok(says) = serde_json::from_str::<Says>(payload) else { return };
        if let Some(told) = says.told.filter(|_| frame == self.target()) {
            if let Some((tag, idle)) = pagescript::parse_told(&told) {
                self.tell(Event::Holds { pane: self.pane, tag, idle });
            } else if let Some((n, points)) = pagescript::parse_points(&told) {
                self.tell(Event::Points { pane: self.pane, n, points });
            } else if let Some(seen) = pagescript::pilot::parse_message(&told) {
                self.tell(Event::PilotSees { pane: self.pane, seen });
            }
        }
        if says.titled && frame == self.target() {
            self.title();
        }
        if let Some(url) = says.stray.filter(|_| self.strays < MOST_STRAYS) {
            self.strays += 1;
            self.tell(Event::Refused { pane: self.pane, why: browser::not_opened(&url), url });
        }
        if let Some(shape) = says.shape {
            let before = std::mem::replace(&mut self.pointed, frame.to_string());
            if before != frame
                && let Some(world) = self.worlds.get(&before)
            {
                self.run_in(world, json!({"expression": "__nyxView.shapes()"}), |_, _| {});
            }
            (self.out)(Told::Shape(shape));
        }
        if let Some([x, y, w, h]) = says.caret {
            self.placed(frame, move |tab, [left, top]| {
                (tab.out)(Told::Caret([left + x, top + y, w, h].map(|n| n * tab.zoom)));
            });
        }
        if let Some(mut list) = says.list {
            let world = self.worlds.get(frame).cloned();
            self.placed(frame, move |tab, [left, top]| {
                list.at = [left + list.at[0], top + list.at[1]].map(|n| n * tab.zoom);
                tab.list = world;
                (tab.out)(Told::List(list));
            });
        }
    }

    /// A frame that runs elsewhere, or a worker, stands still: it goes on once
    /// it is held to the same.
    fn attached(&mut self, from: String, p: &Value) {
        let Some(session) = p["sessionId"].as_str() else { return };
        let info = &p["targetInfo"];
        if info["type"] == "iframe"
            && let Some(page) = &self.page
        {
            let id = info["targetId"].as_str().unwrap_or_default().to_string();
            let part = self.frames.entry(id).or_default();
            part.session = session.to_string();
            if let Some(parent) = info["parentFrameId"].as_str() {
                part.parent = Some(parent.to_string());
            }
            let (tx, number) = (Mutex::new(self.tx.clone()), self.pages);
            let tell = heard_in(page, move |event| drop(lock(&tx).send(Msg::Heard(number, event))));
            let heard = page.running.connection().watch(Some(session), HEARS, tell);
            self.sessions.insert(session.to_string(), Elsewhere { from, _heard: heard });
            for (method, params) in [
                ("Page.enable", json!({})),
                ("Page.setInterceptFileChooserDialog", json!({"enabled": true})),
                ("Fetch.enable", json!({"patterns": [
                    {"resourceType": "Document", "requestStage": "Request"},
                    {"resourceType": "Document", "requestStage": "Response"},
                ], "handleAuthRequests": true})),
                ("Network.enable", json!({})),
                ("Network.setBlockedURLs", self.blocked()),
                ("Target.setAutoAttach", json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true})),
                ("Runtime.addBinding", json!({"name": "__nyxTells", "executionContextName": WORLD})),
                ("Page.addScriptToEvaluateOnNewDocument", json!({"source": format!("{{\n{VIEW}\n}}"), "worldName": WORLD})),
                ("Runtime.enable", json!({})),
            ] {
                self.send_to(session, method, params);
            }
        }
        self.send_to(session, "Runtime.runIfWaitingForDebugger", json!({}));
    }

    /// A frame does not run elsewhere any more, nor do those in it.
    fn detached(&mut self, session: String) {
        let mut gone = vec![session];
        while let Some(session) = gone.pop() {
            self.sessions.remove(&session);
            self.worlds.retain(|_, (of, _)| *of != session);
            // Of what it asked for nothing more is told.
            for (_, (_, number)) in self.numbers.extract_if(|_, (of, _)| *of == session) {
                self.loads.ended(number, Instant::now());
            }
            gone.extend(self.sessions.iter().filter(|(_, e)| e.from == session).map(|(s, _)| s.clone()));
        }
        self.fetches();
    }

    /// The page opened a window: it is not to be, but where it goes is worth
    /// knowing.
    fn windowed(&mut self, of: &str, target: String, session: String, url: String) {
        let Some(page) = &self.page else { return self.engine.closes(&target) };
        let close = |tab: &Tab| tab.root("Target.closeTarget", json!({"targetId": target}));
        if of != self.target() {
            return close(self);
        }
        if browser::url_scheme(&url) == "blob" {
            close(self);
            return self.tell(Event::NewTab { pane: self.pane, url, front: true, asked: false });
        }
        // An address of another program is no document that could be stopped.
        if !url.is_empty() && !may_load(&url) && !is_made(&url) {
            close(self);
            return self.tell(Event::Refused { pane: self.pane, why: browser::not_opened(&url), url });
        }
        let (tx, number) = (self.tx.clone(), self.pages);
        let tx = Mutex::new(tx);
        let heard = page.running.connection().watch(Some(&session), &["Fetch.requestPaused"], move |event| {
            let _ = lock(&tx).send(Msg::Heard(number, event));
        });
        self.send_to(&session, "Fetch.enable", json!({"patterns": [{"requestStage": "Request"}]}));
        self.send_to(&session, "Runtime.runIfWaitingForDebugger", json!({}));
        self.windows.insert(session, Window { target, until: Instant::now() + WINDOW, _heard: heard });
    }

    /// The windows that did not say in time where they go.
    fn close_windows(&mut self) {
        let now = Instant::now();
        let late: Vec<Window> = self.windows.extract_if(|_, w| w.until <= now).map(|(_, w)| w).collect();
        for window in late {
            self.root("Target.closeTarget", json!({"targetId": window.target}));
            self.tell(Event::Refused { pane: self.pane, url: String::new(), why: browser::EMPTY_WINDOW.into() });
        }
    }

    /// The page asks for files: what for is looked up in it first.
    fn chooses(&mut self, session: String, p: &Value) {
        let Some(node) = p["backendNodeId"].as_i64() else { return };
        let many = p["mode"] == "selectMultiple";
        let frame = p["frameId"].as_str().and_then(|f| self.frames.get(f)).map(|f| f.url.clone()).unwrap_or_default();
        // One without an address of its own is of the page's site.
        let host = browser::host_of(&frame).or_else(|| is_made(&frame).then(|| browser::host_of(&self.shown())).flatten()).unwrap_or_default();
        let on = session.clone();
        self.ask(Some(&on), "DOM.describeNode", json!({"backendNodeId": node}), move |tab, result| {
            let folders = result.is_ok_and(|r| {
                r["node"]["attributes"].as_array().is_some_and(|a| a.iter().step_by(2).any(|name| name == "webkitdirectory"))
            });
            let id = browser::next_id();
            tab.asked.insert(id, Asked::Files { session, node, many: many || folders });
            tab.tell(Event::FilesAsked { pane: tab.pane, id, host, many: many || folders, folders });
        });
    }

    /// A download began in one of the pages of Chrome.
    fn sends(&mut self, p: &Value) {
        let Some(frame) = p["frameId"].as_str().and_then(|f| self.frames.get(f)).map(|f| f.url.clone()) else { return };
        let (guid, url) = (p["guid"].as_str().unwrap_or_default().to_string(), p["url"].as_str().unwrap_or_default());
        // Chrome names the file so: nothing else may be meant by it.
        if guid.is_empty() || !guid.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-') {
            return;
        }
        let shown = self.shown();
        let site = browser::host_of(&shown).unwrap_or_default();
        let from = browser::host_of(&frame).unwrap_or_else(|| site.clone());
        // It is somebody's doing since it was asked for, not since the server
        // answered.
        let began = self.since.iter().rev().find(|(u, _)| u == url).map(|(_, at)| *at);
        let began = began.or(self.going.as_ref().map(|g| g.since)).unwrap_or_else(Instant::now);
        let id = browser::next_id();
        self.downloads.insert(guid, Download { id, to: None, complete: false });
        lock(&self.progress).insert(id, (0, None));
        self.tell(Event::DownloadBegan { pane: self.pane, id, began, chosen: false });
        self.tell(Event::DownloadAsked {
            pane: self.pane,
            id,
            host: browser::download_host(url),
            name: p["suggestedFilename"].as_str().unwrap_or_default().to_string(),
            foreign: !browser::same_site(&from, &site),
            began,
        });
    }

    fn receives(&mut self, p: &Value) {
        let guid = p["guid"].as_str().unwrap_or_default();
        let Some(download) = self.downloads.get_mut(guid) else { return };
        let number = |key: &str| p[key].as_f64().filter(|n| *n > 0.0).map(|n| n as u64);
        lock(&self.progress).insert(download.id, (number("receivedBytes").unwrap_or(0), number("totalBytes")));
        match p["state"].as_str() {
            Some("completed") => {
                download.complete = true;
                if download.to.is_some() {
                    self.put_download(guid);
                }
            }
            Some("canceled") => {
                let id = download.id;
                self.drop_download(guid);
                self.tell(Event::DownloadFailed { pane: self.pane, id, why: "the download broke off".into() });
            }
            _ => {}
        }
    }

    /// Where Chrome keeps the file of download `guid`.
    fn kept(&self, guid: &str) -> Option<PathBuf> {
        Some(self.page.as_ref()?.running.downloads.join(guid))
    }

    /// The file is all there, and it is known where it goes.
    fn put_download(&mut self, guid: &str) {
        let (Some(from), Some(download)) = (self.kept(guid), self.downloads.remove(guid)) else { return };
        lock(&self.progress).remove(&download.id);
        let (id, Some(path)) = (download.id, download.to) else { return };
        match put(&from, &path) {
            Ok(()) => self.tell(Event::DownloadDone { pane: self.pane, id, path }),
            Err(e) => {
                let _ = std::fs::remove_file(&from);
                self.tell(Event::DownloadFailed { pane: self.pane, id, why: e.to_string() });
            }
        }
    }

    fn drop_download(&mut self, guid: &str) {
        let Some(download) = self.downloads.remove(guid) else { return };
        lock(&self.progress).remove(&download.id);
        if !download.complete
            && let Some(page) = &self.page
        {
            page.running.cancels(guid, page.context.as_deref());
        }
        if let Some(file) = self.kept(guid) {
            let _ = std::fs::remove_file(file);
        }
    }
}

/// A key as Chrome takes it. There is no `nativeVirtualKeyCode`: with one Chrome gives
/// each key that the page makes nothing of to its own menu, which holds up all of its
/// pages for that long and may carry out one of its commands. NyX has menus of its own.
fn key_params(key: &KeyPress, down: bool) -> Value {
    let kind = match (down, key.text.is_empty()) {
        (false, _) => "keyUp",
        (true, false) => "keyDown",
        (true, true) => "rawKeyDown",
    };
    let mut params = json!({
        "type": kind,
        "modifiers": key.mods.bits(),
        "key": key.key,
        "code": key.code,
        "windowsVirtualKeyCode": key.number,
        "autoRepeat": key.repeat,
        "isKeypad": key.keypad,
    });
    if down && !key.text.is_empty() {
        params["text"] = key.text.as_str().into();
        params["unmodifiedText"] = key.text.as_str().into();
    }
    if down && !key.commands.is_empty() {
        params["commands"] = key.commands.clone().into();
    }
    params
}

#[path = "drag.rs"]
mod drag;

#[cfg(test)]
#[path = "tests.rs"]
mod tests;
