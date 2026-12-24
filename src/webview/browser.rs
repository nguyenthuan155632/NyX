//! The web views pages are browsed in (see `browsing` for what a page
//! does and `pagescript` for the script NyX runs in it). The AppKit side of
//! the browser, as `webview` is for previews.
//!
//! How it differs from a preview:
//! - Pages run their scripts, use the network and keep cookies: the
//!   person's pages in WebKit's default store, the pages an agent opened in
//!   a store of their own (see `Profile`).
//! - The view takes the keys, so typing, input methods, copy and paste work
//!   as in any browser. NyX asks for its own shortcuts back through
//!   `set_key_filter`; those presses go to the window's content view.
//! - `Browser::guard` holds a page to the sites allowed so far.
//!
//! Downloads, file pickers, the camera and the like, and JavaScript panels
//! are refused until the app says it answers for them (`Browser::downloads`,
//! `permissions`, `dialogs`). From then on the page's question is an event
//! with a number, and WebKit waits for the answer to that number. Each is
//! answered once: a page that is left or a view let go is told no.
//! A new window is reported, never made. Certificates are checked by the
//! system alone; nothing here can pass a bad one.
//!
//! Nothing here reads or writes the Keychain: sign-ins and certificates it
//! would supply are declined (see `challenged`), and so is the key WebKit
//! keeps there for the ones pages store (see `store_key`).
//!
//! Everything here runs on the main thread, where web views live.

use std::cell::{Cell, RefCell};
use std::collections::{HashMap, HashSet};
use std::ffi::c_void;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError, mpsc};
use std::time::{Duration, Instant, SystemTime};

use block2::{Block, RcBlock};
use nyx_sight::diff::Tolerance;
use nyx_sight::{Image, Moved};
use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, msg_send_id, sel};
use winit::keyboard::{Key, PhysicalKey};
use winit::platform::scancode::PhysicalKeyExtScancode;

use super::{ABOVE, ALLOW, AT_DOCUMENT_START, CANCEL, Decision, Frame};
use super::{DENY, LINK_ACTIVATED};
use super::{file_url, may_revive, ns_text, nsstring, url_parts, webkit};
use crate::input;
use crate::webmarks::{Area, COLOURS, Marks};
use crate::webpictures::{Made, Wait, Work};

/// Whose cookies and logins a page has.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Profile {
    /// The person's own cookies and logins, kept between launches.
    Person,
    /// A separate store for pages an agent opened: none of the person's
    /// logins.
    Agent,
    /// Kept in memory only: one store for the private views there are, gone
    /// with the last of them.
    Private,
}

/// What a page may ask to use.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Permission {
    Camera,
    Microphone,
    CameraAndMicrophone,
    Location,
    Notifications,
}

/// A JavaScript panel.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dialog {
    /// Something to read: any answer ends it.
    Alert,
    /// Yes or no.
    Confirm,
    /// A line of text.
    Prompt,
    /// The page wants to be asked before it is left: yes leaves it. The words
    /// it has for that are not passed on.
    Leave,
}

/// The answer to a JavaScript panel.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    Ok,
    Cancel,
    /// What was typed, for a `Dialog::Prompt`.
    Text(String),
}

/// NyX's own entries in a page's menu.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MenuItem {
    OpenLinkInNewTab,
    /// The page's address, not the link's: WebKit has its own Copy Link.
    CopyAddress,
    Print,
    ViewSource,
    InspectElement,
}

/// What a page is at now, for the address row.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct State {
    pub url: String,
    /// The address of the page that is there: another than `url` while a
    /// load NyX asked for is under way.
    pub shown: String,
    pub title: String,
    pub loading: bool,
    /// The page that is there is being left: a load that takes its place is
    /// decided, and has not brought its page yet.
    pub leaving: bool,
    pub fetching: Fetching,
    /// 0.0..=1.0
    pub progress: f64,
    pub can_back: bool,
    pub can_forward: bool,
    /// How many pages there are to go back to.
    pub behind: usize,
    /// The page came over https with a certificate the system trusts.
    pub secure: bool,
}

/// What a page fetches now and fetched a moment ago, the oldest first.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Fetching {
    pub loads: Vec<Load>,
}

/// Something a page asked a server for.
#[derive(Clone, Debug, PartialEq)]
pub struct Load {
    /// WebKit's number for it.
    pub id: u64,
    pub what: Fetched,
    pub began: Instant,
    pub ended: Option<Instant>,
    /// How it is told of: its method, and its address without what a query says.
    pub name: Arc<str>,
}

/// What of a page is worth knowing of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Fetched {
    /// What its scripts asked for, scripts and style sheets.
    Data,
    /// Pictures and fonts, which change nothing that is read.
    Picture,
}

/// The loads of a page, the oldest first.
///
/// WebKit does not tell of the end of what a script of the page gave up. It
/// does tell whether anything is on its way, but counts only what began while
/// the page itself loaded, or because of a click or a key.
#[derive(Default)]
pub(super) struct Loads {
    all: Vec<Load>,
    /// Those of them that it counts.
    counted: HashSet<u64>,
    /// Since when some of those are on their way, or none.
    busy: Option<Instant>,
    idle: Option<Instant>,
    /// Those whose answer began, when the last of it came, and for how long
    /// more of it is waited for.
    unread: Vec<(u64, Instant, Duration)>,
}

/// How long a load that ended is remembered: longer than any step waits for
/// what it started.
const REMEMBERED: Duration = Duration::from_secs(15);
/// Most loads of one page that are remembered. The oldest go first.
const MOST_LOADS: usize = 1024;
/// How far the processes of WebKit are apart at the most in what they tell: of
/// a load, and of whether anything is on its way.
const CAUGHT_UP: Duration = Duration::from_millis(100);

impl Loads {
    /// `loading`: the page itself still loads.
    pub(super) fn began(&mut self, id: u64, what: Fetched, name: &str, loading: bool, now: Instant) {
        // One that is sent on to another address is the same.
        if self.all.iter().rev().any(|l| l.id == id && l.ended.is_none()) {
            return;
        }
        if self.all.len() >= MOST_LOADS {
            let oldest = self.all.remove(0);
            self.counted.remove(&oldest.id);
        }
        // It is known to be counted when the count began with it.
        if loading || self.busy.is_some_and(|at| now.saturating_duration_since(at) <= CAUGHT_UP) {
            self.counted.insert(id);
        }
        self.all.push(Load { id, what, began: now, ended: None, name: name.into() });
    }

    pub(super) fn ended(&mut self, id: u64, now: Instant) {
        if let Some(load) = self.all.iter_mut().rev().find(|l| l.id == id) {
            load.ended.get_or_insert(now);
        }
        self.unread.retain(|(of, ..)| *of != id);
        self.counted.remove(&id);
        self.all.retain(|l| l.ended.is_none_or(|at| now.saturating_duration_since(at) < REMEMBERED));
    }

    /// Some of its answer came at `now`. When a page does not read that, its
    /// end is not told of: with no more of it for as long as `most` it counts
    /// as over then. `None`: as long as before.
    pub(super) fn answered(&mut self, id: u64, most: Option<Duration>, now: Instant) {
        match self.unread.iter_mut().find(|(of, ..)| *of == id) {
            Some((_, at, _)) => *at = now,
            None => self.unread.extend(most.map(|most| (id, now, most))),
        }
    }

    /// When the first of those is over.
    pub(super) fn next(&self) -> Option<Instant> {
        self.unread.iter().map(|(_, at, most)| *at + *most).min()
    }

    /// The server sends it for as long as the page listens: nothing waits for
    /// its end.
    pub(super) fn streams(&mut self, id: u64) {
        self.all.retain(|l| l.id != id);
        self.counted.remove(&id);
    }

    /// Something of what WebKit counts is on its way from now on, or nothing.
    fn counts(&mut self, busy: bool, now: Instant) {
        (self.busy, self.idle) = if busy { (Some(now), None) } else { (None, Some(now)) };
        if busy {
            let just = self.all.iter().rev().take_while(|l| now.saturating_duration_since(l.began) <= CAUGHT_UP);
            self.counted.extend(just.filter(|l| l.ended.is_none()).map(|l| l.id));
        }
    }

    pub(super) fn now(&mut self, now: Instant) -> Fetching {
        // Nothing is on its way, and the next load is not only told of late:
        // what has no end by now was given up.
        if let Some(at) = self.idle.take_if(|at| now.saturating_duration_since(*at) >= CAUGHT_UP) {
            for load in self.all.iter_mut().filter(|l| self.counted.contains(&l.id)) {
                load.ended.get_or_insert(at.max(load.began));
            }
            self.counted.clear();
        }
        for (id, at, _) in self.unread.extract_if(.., |(_, at, most)| *at + *most <= now) {
            if let Some(load) = self.all.iter_mut().rev().find(|l| l.id == id) {
                load.ended.get_or_insert(at.max(load.began));
            }
        }
        Fetching { loads: self.all.clone() }
    }
}

/// Most characters of an address in the name of a load.
const MOST_NAMED: usize = 60;

/// How a load of `url` by `method` is told of in a page at `page`: `GET
/// /api/search…`, with the host when that is another.
pub(super) fn load_name(method: &str, url: &str, page: &str) -> String {
    let place = |url: &str| {
        let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
        let end = rest.find(['/', '?', '#']).unwrap_or(rest.len());
        (rest[..end].to_string(), rest[end..].to_string())
    };
    let ((host, path), (own, _)) = (place(url), place(page));
    let (path, more) = path.split_once(['?', '#']).map_or((path.as_str(), false), |(path, _)| (path, true));
    let path = if path.is_empty() { "/" } else { path };
    let named = if host == own { path.to_string() } else { format!("{host}{path}") };
    let cut: String = named.chars().take(MOST_NAMED).collect();
    let more = if more || cut.len() < named.len() { "…" } else { "" };
    format!("{method} {cut}{more}")
}

/// The type of what a server sends for as long as the page listens.
pub(super) fn is_stream(kind: &str) -> bool {
    let kind = kind.trim_start().to_ascii_lowercase();
    ["text/event-stream", "multipart/x-mixed-replace"].iter().any(|s| kind.starts_with(s))
}

/// What a load of WebKit's type `kind` (`_WKResourceLoadInfoResourceType`) is
/// waited for as. Left out: what tells a server something (1 beacon, 2 report,
/// 9 ping), sound and video (7), the page itself (3), whose load NyX knows of,
/// and what has no type (-1), as event streams and the scripts of workers.
fn fetched(kind: isize) -> Option<Fetched> {
    match kind {
        4 | 6 => Some(Fetched::Picture),
        // `fetch`, a script, a style sheet, XMLHttpRequest.
        5 | 10 | 11 | 12 => Some(Fetched::Data),
        _ => None,
    }
}

/// Why a page did not load.
#[derive(Clone, Debug, PartialEq)]
pub enum Failure {
    HostNotFound,
    Offline,
    /// Nothing answers at that address (a closed port).
    Refused,
    /// The site's certificate is not trusted; the text says why.
    Certificate(String),
    Other(String),
}

/// What happened in the browser's web views, for the app to act on. Each
/// names its pane.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The mouse went down in the page: the pane takes the focus.
    Clicked(u64),
    /// The page got a Return or a Space, which press what a click would.
    Pressed(u64),
    /// Address, title, loading, progress or history changed: read `state`.
    Changed(u64),
    /// A page took the place of the one before.
    Committed(u64),
    /// All of its document is there and its scripts ran; pictures and the
    /// like may still load. Not told of a page that sends itself on to
    /// another once those are there. It is so `since` then, which a page at
    /// work can say late.
    Ready { pane: u64, since: Instant },
    /// The main frame finished loading.
    Finished(u64),
    Failed { pane: u64, url: String, failure: Failure },
    /// The page was not loaded again, as `why` says, and is still there.
    Kept { pane: u64, why: String },
    /// The page is to load again, but came of a form that it sent itself: its
    /// address `url` is to be loaded in place of that (see `load`). `ours`:
    /// NyX asked for it, not the page (see `load_made`).
    Again { pane: u64, url: String, ours: bool },
    /// A form for a new window was not sent, as `why` says.
    Unsent { pane: u64, why: String },
    /// The guard stopped a navigation to another site (see `guard`).
    Blocked { pane: u64, url: String },
    /// The page wanted something NyX does not do, and stays: the text says
    /// what. `url`: where it was to go.
    Refused { pane: u64, url: String, why: String },
    Evaluated { pane: u64, tag: u64, result: Result<String, String> },
    /// What the script with this tag waits for in the page is so now (see
    /// `pagescript::wait`).
    /// `idle`: nothing at all in the page changed since the last click or key.
    Holds { pane: u64, tag: u64, idle: bool },
    Shot { pane: u64, tag: u64, png: Option<Vec<u8>> },
    /// What `make` was given is done.
    Made { pane: u64, tag: u64, made: Made },
    /// What is in view changed and came to rest (see `Browser::watch`).
    Moved { pane: u64, tag: u64, moved: Moved },
    /// The page asked for a new window, or a link was clicked with ⌘ or the
    /// middle button; NyX opens it as a tab. A `blob:` address, which the page
    /// made itself, opens in no other view than its own. `front`: it is the one to show,
    /// which it is not for such a click without ⇧. `asked`: it was one, on a
    /// link.
    NewTab { pane: u64, url: String, front: bool, asked: bool },
    /// The end of a `find`: whether there is a match, which is then selected
    /// and in view. `count`: how many the page has, and `at` which of them
    /// (from 1) is selected; `None` when that is not known. A count above
    /// `MOST_COUNTED` says only that there are more than that.
    Found { pane: u64, text: String, matched: bool, at: Option<u32>, count: Option<u32> },
    /// A download began, at that time: `DownloadAsked` follows once its server
    /// answered. `chosen`: the person chose it in the page's menu.
    DownloadBegan { pane: u64, id: u64, began: Instant, chosen: bool },
    /// A download waits for `download_to` or `download_cancel`. `host`: where
    /// it comes from, or the page that made it; empty when unknown. `name`:
    /// what the site calls it, not to be used as a path as it is. `foreign`: a
    /// frame of another site than the page's started it. `began`: when it
    /// became one.
    DownloadAsked { pane: u64, id: u64, host: String, name: String, foreign: bool, began: Instant },
    /// The file is all there.
    DownloadDone { pane: u64, id: u64, path: PathBuf },
    DownloadFailed { pane: u64, id: u64, why: String },
    /// An entry of NyX's in the page's menu was chosen. `link`: the one that
    /// was clicked, for `OpenLinkInNewTab`.
    Menu { pane: u64, item: MenuItem, link: Option<String> },
    /// The page waits for `permission_answer`. `host`: who asks, which may be
    /// a frame's.
    PermissionAsked { pane: u64, id: u64, host: String, kind: Permission },
    /// The page stands still until `dialog_answer`. `default`: what a prompt
    /// starts with.
    /// `ours`: it is whether to leave the page for a load NyX asked for.
    DialogAsked { pane: u64, id: u64, host: String, kind: Dialog, message: String, default: String, ours: bool },
    /// The page waits for `files_answer`. `many`: more than one may be
    /// chosen. `folders`: a folder may be.
    FilesAsked { pane: u64, id: u64, host: String, many: bool, folders: bool },
    /// The page wants to print, and stands still until `Browser::print_asked`
    /// has done that or `print_over`.
    PrintAsked { pane: u64, id: u64 },
    /// The view of the page is back from the whole screen, or is in no window
    /// after that: it is to be placed again (see `Browser::place`).
    Returned(u64),
    /// The page that asked `id` (a permission, a dialog, files) is gone, and
    /// was told no: there is nothing left to answer.
    Withdrawn { pane: u64, id: u64 },
    /// The end of `rules_compile`.
    RulesReady { identifier: String, result: Result<(), String> },
}

/// The store of the pages agents open. Fixed, so it is the same one at
/// every launch.
const AGENT_STORE: &str = "6E1B2A54-8C1D-4B6F-9D3E-7A0C5F4E21B8";
/// The content world NyX's own scripts run in, apart from the page's.
const WORLD: &str = "NyX";
/// What those scripts send word to, as `webkit.messageHandlers.nyx`. The
/// page's own scripts have no such thing.
const TELLS: &str = "nyx";
/// The Safari version sites are told when the one installed is not known.
const SAFARI: &str = "18.6";

/// What is asked before a page is left that wants that.
pub(super) const LEAVES: &str = "What you typed in it may not be saved.";
/// How long a dialog is there before the page is said to have stood in it.
const STOOD: Duration = Duration::from_millis(500);
/// How long a page has after a dialog to answer WebKit again. WebKit tells of
/// a hang only once, so what it said while the dialog was there is kept.
const CATCHES_UP: Duration = Duration::from_secs(3);
/// The most text of a page's dialog that is passed on, in characters.
pub(super) const MAX_MESSAGE: usize = 4000;
/// The most matches of a search that are counted.
pub const MOST_COUNTED: u32 = 10_000;
/// The most of a page's source, in bytes.
const MAX_SOURCE: usize = 5 << 20;

/// `WKNavigationActionPolicyDownload` and `WKNavigationResponsePolicyDownload`.
const DOWNLOAD: isize = 2;
/// `WKPermissionDecisionGrant`.
const GRANT: isize = 1;
/// The middle button in a navigation action, which counts them as bits.
const MIDDLE: isize = 4;
/// `WKAudiovisualMediaTypeAudio`.
const AUDIO: usize = 1;
/// `WKNavigationType`: a form sent, by its button or by a script. One sent
/// with fetch is no navigation, and is not seen here.
const FORM_SUBMITTED: isize = 1;
const BACK_FORWARD: isize = 2;
const RELOAD: isize = 3;
/// A page that came from a form, asked for again with what the form sent.
const FORM_RESUBMITTED: isize = 4;
/// `NSURLSessionAuthChallengeDisposition`.
const DEFAULT_HANDLING: isize = 1;
const REJECT_SPACE: isize = 3;
/// The codes of the keys that press a button or a link: Return, Space, and the
/// keypad's Enter.
pub(super) const PRESSES: [u16; 3] = [36, 49, 76];
/// `WKFullscreenState`: not at all, on its way there, and there. One more is
/// the way back.
const NOT_FULL: isize = 0;
const ENTERS_FULL: isize = 1;
const FULL: isize = 2;
/// What a view is observed for: its `WKFullscreenState`.
const FULLSCREEN: &str = "fullscreenState";
/// WebKit's own: whether anything it counts is on its way (see `Loads`).
const REQUESTS: &str = "_networkRequestsInProgress";
/// `NSBitmapImageFileTypePNG`.
const PNG: usize = 4;
/// `NSEventTypeKeyDown`.
const KEY_DOWN: usize = 10;
/// `NSEventModifierFlags`.
const SHIFT: usize = 1 << 17;
const CONTROL: usize = 1 << 18;
const OPTION: usize = 1 << 19;
const COMMAND: usize = 1 << 20;

type KeyFilter = fn(u64, &str, bool, bool, bool, bool) -> bool;

thread_local! {
    /// What each live web view (by address) is doing.
    static VIEWS: RefCell<HashMap<usize, Entry>> = RefCell::new(HashMap::new());
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static WAKE: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
    static KEYS: Cell<Option<KeyFilter>> = const { Cell::new(None) };
    static DELEGATE: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static STORE_DELEGATE: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    /// What pages wait for an answer to.
    static WAITING: RefCell<HashMap<u64, Waiting>> = RefCell::new(HashMap::new());
    static DOWNLOADS: RefCell<HashMap<u64, Download>> = RefCell::new(HashMap::new());
    /// The pane and the link of the page menu opened last.
    static MENU: RefCell<Option<(u64, Option<String>)>> = const { RefCell::new(None) };
    /// The agents' store where macOS keeps none by name (before 14): made
    /// once, so that their pages share it.
    static AGENTS: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    /// The private views' store, and how many of them there are.
    static PRIVATE: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static PRIVATE_VIEWS: Cell<usize> = const { Cell::new(0) };
    /// The compiled content rules.
    static RULES: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    /// The views let go while they had the whole screen: kept until that is
    /// over (see `view_changed`).
    static LEAVING: RefCell<Vec<Retained<AnyObject>>> = const { RefCell::new(Vec::new()) };
}

pub(super) fn next_id() -> u64 {
    /// Chrome's pages ask from threads of their own, and share the numbers.
    static LAST: AtomicU64 = AtomicU64::new(1);
    LAST.fetch_add(1, Ordering::Relaxed)
}

struct Entry {
    pane: u64,
    /// The tag of the wait its pictures are taken for (see `Browser::watch`).
    watched: Option<u64>,
    /// The host of the page shown: the one a page may always go to.
    host: Option<String>,
    /// Its address, as it was when the page got here.
    url: String,
    /// The navigation under way.
    started: Option<Started>,
    /// The load that is to take the place of the page.
    going: Option<Going>,
    /// How many pages came so far: tells an answer of one gone since.
    pages: u64,
    /// The last page's server said that it goes on to another by itself.
    refreshes: bool,
    /// WebKit put an empty page where `started` led: its end is no news.
    lost: bool,
    /// Where the one form goes that may be sent while there is a guard.
    form: Option<String>,
    /// The other hosts allowed, while there is a guard.
    hosts: Option<Vec<String>>,
    /// The load NyX itself asked for, until it shows or fails.
    pass: Option<Pass>,
    /// When its content process ended lately (see `may_revive`).
    deaths: Vec<Instant>,
    /// It ended, and no page is there again yet.
    dead: bool,
    /// Whether the app answers for downloads, permissions and dialogs; what
    /// it does not answer for is refused.
    downloads: bool,
    permissions: bool,
    dialogs: bool,
    /// It has the content rules, or gets them once they are compiled.
    rules: bool,
    /// The number of the last search.
    search: u64,
    /// What WebKit said is under the mouse as a menu opens: a link or none.
    /// `None` when it did not say.
    under: Option<Option<String>>,
    /// An input method composes text in the page (see `composes`).
    composing: bool,
    /// The person chose to stay on the page when it was to be left. WebKit
    /// tells nobody that the load is over, and its view says for good that it
    /// loads the other address.
    stayed: bool,
    /// A navigation of the page itself was let through and has not begun:
    /// what is asked before leaving is about that one, else about a frame.
    leaves: bool,
    /// It is the one NyX asked for, not the page's own doing.
    ours: bool,
    /// The navigation NyX asked for last.
    asked: Option<Retained<AnyObject>>,
    /// The page answers nothing any more, says WebKit: a load would wait for
    /// it for good.
    hangs: bool,
    /// When the person last answered a dialog it stood still in: until then it
    /// could not answer WebKit, which may have taken that for a hang.
    freed: Option<Instant>,
    /// NyX ends its process for that, for a load of its own that comes next.
    ended: bool,
    forms: Forms,
    full: Full,
    loads: Loads,
}

/// What decides whether the page may have the whole screen.
#[derive(Default)]
struct Full {
    /// The last click or key in the page was the person's, not an agent's.
    by_person: bool,
    /// It is to end as soon as it is there: WebKit does not end it before.
    ends: bool,
}

impl Full {
    /// Whether the page, which just got the whole screen, has to give it back.
    /// `driven`: an agent drives.
    fn gives_back(&mut self, driven: bool) -> bool {
        std::mem::take(&mut self.ends) || driven || !self.by_person
    }
}

/// Most addresses kept in `Forms::unasked`.
const MOST_UNASKED: usize = 32;

/// What there is to know of the page's forms that nobody pressed a button
/// for. Some sites answer with a page that checks the browser and then sends
/// itself a form, before they show anything.
#[derive(Default)]
struct Forms {
    /// An agent clicked, typed or pressed a key in the page since it got here.
    acted: bool,
    /// An agent clicked in a frame of it: what those of its site send is held
    /// to the same as what the page itself sends.
    inside: bool,
    /// The person clicked in it, or pressed a key that does the same.
    touched: bool,
    /// The page sent itself the one form it may while an agent drives.
    sent: bool,
    /// It came of a form, or was gone back to, as what was done in it then is
    /// not known any more: it may not send one while an agent drives. Nor may
    /// a page it goes on to by itself.
    answer: bool,
    /// The same, but not for a form that is in `unasked`: a form it sends
    /// itself may be what somebody wanted.
    from_form: bool,
    /// How the page goes on, until the next one is there.
    next: Next,
    /// NyX asked for the page that is there again, not for another.
    reloads: bool,
    /// The addresses, without the part after `#`, of the pages that came of a
    /// form a page sent itself: those load again without it.
    unasked: Vec<String>,
}

/// What is known of the page to come.
#[derive(Clone, Copy, Default)]
struct Next {
    form: Option<NextForm>,
    /// It is one of the history.
    back: bool,
    /// What goes over to it from the page that is there.
    answer: bool,
    from_form: bool,
}

/// A form on its way.
#[derive(Clone, Copy)]
struct NextForm {
    /// The page sent it to its own address, and nobody had touched the page.
    unasked: bool,
    /// It is the one a page may send while an agent drives.
    own: bool,
}

impl Forms {
    /// Whether the page at `page` may send a form to `to` while an agent
    /// drives, though the person was not asked: the first it sends, to its
    /// own site, when the agent did nothing in it that could be behind it.
    fn may_send(&self, to: &str, page: &str) -> bool {
        !self.acted && !self.sent && !self.answer && same_origin(to, page)
    }

    /// Whether a frame of `host` in the page of `page` may send no form the
    /// person was not asked about, as the page itself may not.
    fn holds_frame(&self, host: &str, page: Option<&str>) -> bool {
        self.inside && page.is_some_and(|page| same_site(host, page))
    }

    /// The page at `page` goes on to `to`; `kind` and `method` are the
    /// navigation's. `own`: only `may_send` lets it. `ours`: NyX asked for it.
    fn goes(&mut self, to: &str, page: &str, kind: isize, method: &str, own: bool, ours: bool) {
        self.sent |= own;
        let nobody = !self.acted && !self.touched;
        let unasked = nobody && !self.from_form && method.eq_ignore_ascii_case("POST") && whole(to) == whole(page);
        // A page that goes on by itself does not start anew.
        let alone = nobody && !ours;
        self.next = Next {
            form: (kind == FORM_SUBMITTED).then_some(NextForm { unasked, own }),
            back: kind == BACK_FORWARD,
            answer: alone && (self.answer || self.sent),
            from_form: alone && self.from_form,
        };
    }

    /// Whether a server sends the form that only `may_send` let through on to
    /// `to`, where the page at `page` may not send it. A redirect that gets a
    /// page takes no form along.
    fn strays(&self, to: &str, page: &str, method: &str) -> bool {
        self.next.form.is_some_and(|form| form.own) && !method.eq_ignore_ascii_case("GET") && !same_origin(to, page)
    }

    /// The page at `url` is there.
    fn arrives(&mut self, url: &str) {
        let next = std::mem::take(&mut self.next);
        let mut unasked = std::mem::take(&mut self.unasked);
        if let Some(form) = next.form {
            unasked.retain(|u| u != whole(url));
            if form.unasked {
                unasked.push(whole(url).to_string());
            }
            if unasked.len() > MOST_UNASKED {
                unasked.remove(0);
            }
        }
        *self = Forms {
            answer: next.answer || next.back || next.form.is_some(),
            from_form: next.back || next.form.map_or(next.from_form, |form| !form.unasked),
            unasked,
            ..Forms::default()
        };
    }

    /// Whether the page that was at `page` when it got here can load again,
    /// at `url`, without the form it came of. `reloads`: it is that page that
    /// is asked for, though it may have given itself another address since.
    fn loads_without(&self, url: &str, page: &str, reloads: bool) -> bool {
        (reloads || whole(url) == whole(page)) && self.unasked.iter().any(|u| u == whole(page))
    }
}

type Reply<A> = RcBlock<dyn Fn(A)>;

/// A handler of WebKit's that must be called once.
enum Handler {
    Permit(Reply<isize>),
    Notify(Reply<Bool>),
    Alert(RcBlock<dyn Fn()>),
    Confirm(Reply<Bool>),
    Prompt(Reply<*mut AnyObject>),
    /// Whether the page in `view` may be left, or only a frame in it.
    /// `ours`: for a load NyX asked for.
    Leave { done: Reply<Bool>, view: usize, frame: bool, ours: bool },
    Files { done: Reply<*mut AnyObject>, many: bool },
    /// The page goes on once it is printed. `frame`: the part of it to print,
    /// a `_WKFrameHandle`.
    Print { done: RcBlock<dyn Fn()>, frame: Option<Retained<AnyObject>> },
}

impl Handler {
    /// What the page is told when nobody says yes. None can hold on to the
    /// person.
    fn refuse(self) {
        match self {
            Handler::Permit(done) => done.call((DENY,)),
            Handler::Notify(done) | Handler::Confirm(done) => done.call((Bool::NO,)),
            Handler::Alert(done) | Handler::Print { done, .. } => done.call(()),
            Handler::Leave { done, .. } => done.call((Bool::YES,)),
            Handler::Prompt(done) | Handler::Files { done, .. } => done.call((std::ptr::null_mut(),)),
        }
    }
}

struct Waiting {
    /// The view, by address, and its pane.
    view: usize,
    pane: u64,
    asked: Instant,
    handler: Handler,
}

/// A file on its way. It may outlive the view it started in: a tab opened
/// only for it is closed at once.
struct Download {
    view: usize,
    pane: u64,
    /// The WKDownload.
    object: Retained<AnyObject>,
    /// The host of the page or frame that started it.
    from: String,
    /// That was a frame of another site than the page's.
    foreign: bool,
    began: Instant,
    /// Told where the file goes, once.
    decide: Option<Reply<*mut AnyObject>>,
    /// Where it goes, and when that was said: no file was there then.
    to: Option<(PathBuf, SystemTime)>,
}

/// Where a navigation started for: a redirect may still lead to its host.
struct Started {
    host: String,
    url: String,
}

/// A load on its way, from when it was let through. WebKit may take a while to
/// begin it: another site gets a process of its own first.
struct Going {
    /// The address of the WKNavigation, only to compare.
    navigation: usize,
    since: Instant,
    begun: bool,
}

/// How long one that was let through may take to begin. All do, or fail; this
/// is so that one that does neither holds nothing up.
const BEGINS: Duration = Duration::from_secs(3);

impl Going {
    fn is_under_way(&self, now: Instant) -> bool {
        self.begun || now.saturating_duration_since(self.since) < BEGINS
    }
}

/// A load NyX asked for: the guard lets it through, but not where a server
/// sends it on to.
struct Pass {
    host: Option<String>,
    /// The WKNavigation WebKit made for it, to tell its end from another's.
    navigation: Option<Retained<AnyObject>>,
}

/// `wake` is called (on the main thread) when there are events to take.
pub fn set_waker(wake: impl Fn() + 'static) {
    WAKE.with(|w| *w.borrow_mut() = Some(Box::new(wake)));
}

/// The events since the last call.
pub fn take_events() -> Vec<Event> {
    EVENTS.with(|e| std::mem::take(&mut *e.borrow_mut()))
}

pub(super) fn push(event: Event) {
    EVENTS.with(|e| e.borrow_mut().push(event));
    WAKE.with(|w| {
        if let Some(wake) = w.borrow().as_ref() {
            wake();
        }
    });
}

/// Which key presses NyX takes from a focused page instead of the page: its
/// pane, the characters (see `key_chars`), then ⌘ ⇧ ⌥ ⌃. Those are handed to
/// NyX's own view as ordinary key presses. Shift can still be in them: ⇧⌘T
/// may ask about "T".
pub fn set_key_filter(takes: fn(u64, &str, bool, bool, bool, bool) -> bool) {
    KEYS.set(Some(takes));
}

/// Gives the keys back to NyX's view (`content`: the window's content view).
pub(super) fn release_keys(content: &AnyObject) {
    // SAFETY: on the main thread; `content` is a live NSView, and a view
    // may be made its own window's first responder.
    unsafe {
        let window: Option<Retained<AnyObject>> = msg_send_id![content, window];
        if let Some(window) = window {
            let _: bool = msg_send![&window, makeFirstResponder: content];
        }
    }
}

/// What to do with a navigation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Verdict {
    Allow,
    Cancel,
    /// Cancelled by the guard, and reported.
    Block,
    /// Not shown but kept as a file.
    Download,
}

/// Whether a click with these `flags` and this `button` (see `MIDDLE`) asks
/// for a new tab: `Some(true)` for one in front.
fn in_new_tab(flags: usize, button: isize) -> Option<bool> {
    (flags & COMMAND != 0 || button == MIDDLE).then_some(flags & SHIFT != 0)
}

/// Whether a Content-Disposition header says to keep a file, not to show it.
fn is_attachment(header: &str) -> bool {
    header.split(';').next().unwrap_or_default().trim().eq_ignore_ascii_case("attachment")
}

/// Where a download of `url` comes from; a page makes `blob:` ones itself.
pub(super) fn download_host(url: &str) -> String {
    host_of(url.strip_prefix("blob:").unwrap_or(url)).unwrap_or_default()
}

/// Whether two hosts are one site's: the same, or one is a part of the other,
/// as `files.a.test` is of `a.test`.
pub(super) fn same_site(a: &str, b: &str) -> bool {
    let part = |of: &str, all: &str| of.strip_suffix(all).is_some_and(|rest| rest.ends_with('.'));
    !a.is_empty() && !b.is_empty() && (a == b || part(a, b) || part(b, a))
}

/// The first `most` bytes of `text`, or fewer: no character is cut.
fn cut(mut text: String, most: usize) -> String {
    text.truncate(text.floor_char_boundary(most));
    text
}

/// The kinds of data to remove, of `all` a store can have. What a page keeps
/// in a cache of its own goes with its data, not with the browser's cache.
/// What Screen Time counted is not NyX's to clear.
fn data_types(all: Vec<String>, site: bool, cache: bool) -> Vec<String> {
    let wanted = |kind: &String| match kind.as_str() {
        "WKWebsiteDataTypeScreenTime" => false,
        "WKWebsiteDataTypeDiskCache" | "WKWebsiteDataTypeMemoryCache" | "WKWebsiteDataTypeOfflineWebApplicationCache" => cache,
        _ => site,
    };
    all.into_iter().filter(wanted).collect()
}

/// A row of the menu WebKit made: its identifier, or a line.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Row<'a> {
    Item(&'a str),
    Line,
}

/// A row of the menu shown.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Slot {
    /// WebKit's, by its place.
    Kept(usize),
    /// WebKit's Open Link in New Window under NyX's name: what it asks for
    /// is an `Event::NewTab`.
    AsTab(usize),
    /// WebKit's Download Image under the name other browsers have for it.
    Save(usize),
    Own(MenuItem),
    Line,
}

/// Selects nothing any more, in the frames of the page's own site too. A
/// caret stays: a field without it takes no key, though it has the focus.
/// What is selected in a text field is no part of the selection told, and
/// ends in a caret where it began: a search goes on from there.
pub(super) const DESELECT: &str = r#"(() => {
  const drop = (d) => {
    const s = d.getSelection();
    if (s && !s.isCollapsed) s.removeAllRanges();
    const a = d.activeElement;
    if (typeof a?.selectionStart === "number" && a.selectionStart !== a.selectionEnd) a.setSelectionRange(a.selectionStart, a.selectionStart);
    for (const f of d.querySelectorAll("iframe, frame")) if (f.contentDocument) drop(f.contentDocument);
  };
  drop(document);
  return "";
})()"#;

/// Notes where the caret is in the field or the editor that has the focus, or
/// what is selected there and from which end.
/// WebKit forgets that of an editor once the page has not the keys, and puts
/// it at the very start when they come back.
const KEEP_CARET: &str = r#"(() => {
  let d = document;
  while (d.activeElement?.contentDocument) d = d.activeElement.contentDocument;
  const a = d.activeElement, s = d.getSelection();
  let kept = null;
  if (a?.isContentEditable) kept = s?.rangeCount ? { a, range: s.getRangeAt(0).cloneRange(), back: s.anchorNode !== s.getRangeAt(0).startContainer || s.anchorOffset !== s.getRangeAt(0).startOffset } : null;
  else if (typeof a?.selectionStart === "number") kept = { a, from: a.selectionStart, to: a.selectionEnd, way: a.selectionDirection, long: a.value.length };
  globalThis.__nyxCaret = kept;
  return "";
})()"#;

/// Puts the caret back where `KEEP_CARET` found it, if the focus is still
/// there and the text too.
const PUT_CARET: &str = r#"(() => {
  const k = globalThis.__nyxCaret;
  globalThis.__nyxCaret = null;
  let d = document;
  while (d.activeElement?.contentDocument) d = d.activeElement.contentDocument;
  if (!k || d.activeElement !== k.a) return "";
  // A match outside the frame took the keys to where it is.
  if (d !== document) d.defaultView.focus();
  if (!k.range) {
    if (k.a.value.length === k.long) k.a.setSelectionRange(k.from, k.to, k.way);
  } else if (k.a.contains(k.range.startContainer) && k.a.contains(k.range.endContainer)) {
    const { startContainer: from, startOffset: at, endContainer: to, endOffset: end } = k.range;
    if (k.back) d.getSelection().setBaseAndExtent(to, end, from, at);
    else d.getSelection().setBaseAndExtent(from, at, to, end);
  }
  return "";
})()"#;

/// The identifiers of WebKit's menu entries all start so.
const MENU_PREFIX: &str = "WKMenuItemIdentifier";
const SAVE_IMAGE: &str = "Save Image";

/// The page's menu: WebKit's without the entries that open windows or save a
/// video, and NyX's. Those that save an image or what a link leads to start a
/// download (see `chosen_download`). `under`: the link that was clicked, `None`
/// when it is not known whether there is one.
fn page_menu(rows: &[Row], under: Option<Option<&str>>) -> Vec<Slot> {
    let to_web = under.flatten().is_some_and(|url| matches!(url_scheme(url).as_str(), "http" | "https"));
    let mut slots = Vec::new();
    let mut inspect = Slot::Own(MenuItem::InspectElement);
    // One line between entries, none at the top.
    let line = |slots: &mut Vec<Slot>| {
        if !matches!(slots.last(), None | Some(Slot::Line)) {
            slots.push(Slot::Line);
        }
    };
    for (i, row) in rows.iter().enumerate() {
        let Row::Item(id) = row else {
            line(&mut slots);
            continue;
        };
        match id.strip_prefix(MENU_PREFIX).unwrap_or_default() {
            "OpenLinkInNewWindow" if under.is_none() => slots.push(Slot::AsTab(i)),
            "OpenLinkInNewWindow" if to_web => slots.push(Slot::Own(MenuItem::OpenLinkInNewTab)),
            "OpenLinkInNewWindow" | "OpenImageInNewWindow" | "OpenMediaInNewWindow" | "OpenFrameInNewWindow" => {}
            "DownloadImage" => slots.push(Slot::Save(i)),
            "DownloadLinkedFile" if under.is_none() || to_web => slots.push(Slot::Kept(i)),
            "DownloadLinkedFile" | "DownloadMedia" => {}
            // WebKit's own goes to the very element.
            "InspectElement" => inspect = Slot::Kept(i),
            _ => slots.push(Slot::Kept(i)),
        }
    }
    if to_web && !slots.contains(&Slot::Own(MenuItem::OpenLinkInNewTab)) {
        slots.insert(0, Slot::Own(MenuItem::OpenLinkInNewTab));
    }
    line(&mut slots);
    slots.extend([MenuItem::CopyAddress, MenuItem::Print, MenuItem::ViewSource].map(Slot::Own));
    slots.push(inspect);
    slots
}

impl MenuItem {
    /// Each in its place: the entry's tag is that place.
    const ALL: [MenuItem; 5] =
        [MenuItem::OpenLinkInNewTab, MenuItem::CopyAddress, MenuItem::Print, MenuItem::ViewSource, MenuItem::InspectElement];

    fn title(self) -> &'static str {
        match self {
            MenuItem::OpenLinkInNewTab => "Open Link in New Tab",
            MenuItem::CopyAddress => "Copy Address",
            MenuItem::Print => "Print\u{2026}",
            MenuItem::ViewSource => "View Source",
            MenuItem::InspectElement => "Inspect Element",
        }
    }
}

/// Where a navigation goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Goes {
    /// The page itself.
    Page,
    /// A frame in it.
    Frame,
    /// A window to be made: WebKit asks for it next (see `new_window`).
    Window,
}

/// Whether a navigation to `url` goes ahead. `ours`: it is the load NyX
/// asked for. `host`: where it may go under any guard (see `home`).
/// `hosts`: the guard, if any.
fn decide(url: &str, goes: Goes, ours: bool, host: Option<&str>, hosts: Option<&[String]>) -> Verdict {
    if !is_web(url) {
        return Verdict::Cancel;
    }
    let to = match url_scheme(url).as_str() {
        "http" | "https" => host_of(url),
        // Pages made in place (`about:blank`, `blob:`): no site to go to.
        _ => return Verdict::Allow,
    };
    let Some(hosts) = hosts.filter(|_| goes == Goes::Page && !ours) else {
        return Verdict::Allow;
    };
    let Some(to) = to else {
        return Verdict::Block;
    };
    if host == Some(to.as_str()) || hosts.iter().any(|h| plain_host(h) == to) { Verdict::Allow } else { Verdict::Block }
}

/// The host a navigation may always go to: the page's own, or for a
/// server's redirect the one the navigation `started` for. A redirect is
/// not let back to the page's host for being there: the page may be one
/// the guard would not open.
fn home<'a>(redirect: bool, page: Option<&'a str>, started: Option<&'a str>) -> Option<&'a str> {
    if redirect { started } else { page }
}

/// Whether a navigation sends a form it may not. `kind`: its
/// `WKNavigationType`. `guarded`: an agent drives. `form`: where the form
/// goes that the person allowed.
fn sends_unasked(url: &str, kind: isize, guarded: bool, form: Option<&str>) -> bool {
    // What a form that gets its page sends is in the address.
    let place = |u: &str| u.split(['?', '#']).next().unwrap_or_default().to_string();
    // A page may ask that what it sends goes over https instead.
    let safer = |form: &str| form.strip_prefix("http://").map(|rest| format!("https://{rest}"));
    let fits = |form: &str| place(form) == place(url) || safer(form).is_some_and(|form| place(&form) == place(url));
    guarded && kind == FORM_SUBMITTED && !form.is_some_and(fits)
}

/// Whether a navigation of the page itself would send a form again.
fn sends_again(kind: isize, method: &str) -> bool {
    kind == FORM_RESUBMITTED || (kind == RELOAD && method.eq_ignore_ascii_case("POST"))
}

/// What is told of a load that would send a form again: the page stays as it
/// is, unless its process is `dead` and nothing of it is left to see.
fn not_again(pane: u64, url: &str, dead: bool) -> Event {
    let why = "Loading it again would send the form again".to_string();
    if dead { Event::Failed { pane, url: url.to_string(), failure: Failure::Other(why) } } else { Event::Kept { pane, why } }
}

/// What is told of a window that has no address: a script may fill it.
pub(super) const EMPTY_WINDOW: &str = "the page opened an empty window, which NyX does not show";

/// What comes of a window a page wants for `url`. It opens as a load of its
/// own, which cannot take along what a form sends in another way than in the
/// address.
pub(super) fn window_wanted(pane: u64, url: String, method: &str, front: bool) -> Event {
    if method.is_empty() || method.eq_ignore_ascii_case("GET") {
        Event::NewTab { pane, url, front, asked: false }
    } else {
        Event::Unsent { pane, why: "NyX cannot send a form to a new window, so it was not sent".into() }
    }
}

/// Whether `url` is a part of the page at `page`: going there loads nothing,
/// and WebKit tells of no end. The address of that very part loads it again,
/// but leads to no other site either.
fn is_part_of(url: &str, page: &str) -> bool {
    url.contains('#') && whole(url) == whole(page)
}

/// Whether a navigation of the page at `page` to `url` is one `Forms` is to
/// know of. Going to a part of the page is not: it ends no form on its way.
/// A reload is, also at the address of a part. Going back to one is left out:
/// WebKit may load nothing for it, and a form on its way must stay known.
fn goes_on(url: &str, page: &str, kind: isize) -> bool {
    matches!(kind, FORM_SUBMITTED | RELOAD) || !is_part_of(url, page)
}

/// `url` without the part of the page it names.
fn whole(url: &str) -> &str {
    url.split('#').next().unwrap_or_default()
}

/// Whether `to` is on the site of `page`, at the same port and no less
/// protected: a form may not leave https.
fn same_origin(to: &str, page: &str) -> bool {
    let port = |url: &str| {
        let authority = url.split_once("://")?.1.split(['/', '?', '#']).next()?;
        let (_, port) = authority.rsplit_once(':')?;
        port.parse::<u16>().ok()
    };
    let host = host_of(to);
    let safe = url_scheme(to) == "https" || url_scheme(page) != "https";
    host.is_some() && host == host_of(page) && port(to) == port(page) && safe
}

/// Why a navigation to `url` is refused, by its scheme.
pub(super) fn not_opened(url: &str) -> String {
    match url_scheme(url).as_str() {
        "" => "NyX does not open this address".into(),
        "file" => "NyX does not open files as web pages".into(),
        scheme => format!("NyX does not open {scheme}: links"),
    }
}

/// Whether WebKit put an empty page (`url`) where an address was to load.
fn is_lost(url: &str, started: Option<&Started>) -> bool {
    started.is_some() && matches!(url, "" | "about:blank")
}

/// The address to show. `url`: the view's own, which during a load is where
/// it goes. `ours`: NyX asked for that load. `item`: the history's entry,
/// `at`: the page's address when it got here. A page that starts a load does
/// not get to name the site before it is there.
fn shown_url(url: String, ours: bool, loading: bool, item: Option<String>, at: &str) -> String {
    if ours || !loading {
        return url;
    }
    // Going back moves the history first; the page is still the old one.
    match item {
        Some(item) if at.is_empty() || host_of(&item) == host_of(at) => item,
        _ if !at.is_empty() => at.to_string(),
        _ => url,
    }
}

/// `url` as WebKit writes it, its host in ASCII (`xn--…`), so that what the
/// person is asked, what is kept and what the guard compares are the same.
/// `None` for what is no address, or has a host that stays unclear.
pub fn plain_url(url: &str) -> Option<String> {
    // SAFETY: Foundation's messages; `URLWithString:` answers nil for what
    // is not a URL.
    let text = unsafe {
        let address: Option<Retained<AnyObject>> = msg_send_id![class!(NSURL), URLWithString: &*nsstring(url)];
        url_parts(Retained::as_ptr(&address?).cast_mut())?.0
    };
    match url_scheme(&text).as_str() {
        "http" | "https" => {}
        "" => return None,
        _ => return Some(text),
    }
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':');
    host_of(&text).is_some_and(|h| h.chars().all(plain)).then_some(text)
}

pub(super) fn url_scheme(url: &str) -> String {
    url.split_once(':').map(|(s, _)| s.to_ascii_lowercase()).unwrap_or_default()
}

/// Whether the browser goes to `url` at all: not to mail, files or other
/// apps.
fn is_web(url: &str) -> bool {
    matches!(url_scheme(url).as_str(), "http" | "https" | "about" | "blob" | "data")
}

/// The host of an http or https URL as WebKit writes it, in the form hosts
/// are compared in (see `plain_host`).
pub(super) fn host_of(url: &str) -> Option<String> {
    let (scheme, rest) = url.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("http") && !scheme.eq_ignore_ascii_case("https") {
        return None;
    }
    let authority = rest.split(['/', '\\', '?', '#']).next()?;
    let address = authority.rsplit('@').next()?;
    let host = match address.find(']') {
        // An IPv6 address, whose colons are not a port's.
        Some(end) if address.starts_with('[') => &address[..=end],
        _ => address.split(':').next()?,
    };
    let host = plain_host(host);
    (!host.is_empty()).then_some(host)
}

/// A host as it is compared: lower case, without `www.`, the brackets of an
/// IPv6 address or a final dot.
fn plain_host(host: &str) -> String {
    let host = host.trim().to_ascii_lowercase();
    let host = host.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.');
    host.strip_prefix("www.").unwrap_or(host).to_string()
}

/// What an error WebKit reports means; `None` when nothing went wrong: the
/// load was stopped or replaced, or NyX refused it and said so already.
fn failure(domain: &str, code: isize, text: &str) -> Option<Failure> {
    match (domain, code) {
        ("NSURLErrorDomain", -999) => None,
        // Cancelled by the policy, or handed to a media player.
        ("WebKitErrorDomain", 102 | 204) => None,
        // No such name, or the lookup failed.
        ("NSURLErrorDomain", -1003 | -1006) => Some(Failure::HostNotFound),
        ("NSURLErrorDomain", -1009) => Some(Failure::Offline),
        ("NSURLErrorDomain", -1004) => Some(Failure::Refused),
        ("NSURLErrorDomain", -1204..=-1201) => Some(Failure::Certificate(text.to_string())),
        ("WebKitBlobResource", _) => Some(Failure::Other("What the page had made is gone".into())),
        _ => Some(Failure::Other(text.to_string())),
    }
}

/// The editing command of a key press with ⌘, as an Edit menu has it. NyX
/// has no such menu, and WebKit leaves these to it.
pub(super) fn edit_action(chars: &str, cmd: bool, shift: bool, option: bool, ctrl: bool) -> Option<&'static str> {
    if !cmd || option || ctrl {
        return None;
    }
    match (chars.to_lowercase().as_str(), shift) {
        ("c", false) => Some("copy:"),
        ("x", false) => Some("cut:"),
        ("v", false) => Some("paste:"),
        ("a", false) => Some("selectAll:"),
        ("z", false) => Some("undo:"),
        ("z", true) => Some("redo:"),
        _ => None,
    }
}

/// The part Safari adds to the user agent WKWebView has: without it some
/// sites take the view for an old browser.
fn agent_suffix(version: Option<&str>) -> String {
    let good = |v: &&str| v.starts_with(|c: char| c.is_ascii_digit()) && v.chars().all(|c| c.is_ascii_digit() || c == '.');
    format!("Version/{} Safari/605.1.15", version.filter(good).unwrap_or(SAFARI))
}

/// The version of the Safari installed.
fn safari_version() -> Option<String> {
    // SAFETY: Foundation's messages; both may answer nil.
    unsafe {
        let bundle: Option<Retained<AnyObject>> = msg_send_id![class!(NSBundle), bundleWithPath: &*nsstring("/Applications/Safari.app")];
        let version: Option<Retained<AnyObject>> =
            msg_send_id![&bundle?, objectForInfoDictionaryKey: &*nsstring("CFBundleShortVersionString")];
        ns_text(&*version?)
    }
}

/// The store of `profile`, with NyX's answers for what it asks.
fn data_store(profile: Profile) -> Option<Retained<AnyObject>> {
    let store = find_store(profile)?;
    // SAFETY: on the main thread; WebKit's own message, asked for first. The
    // store does not hold its delegate, which is kept for good.
    unsafe {
        let known: bool = msg_send![&store, respondsToSelector: sel!(set_delegate:)];
        if known && let Some(delegate) = store_delegate() {
            let _: () = msg_send![&store, set_delegate: &*delegate];
        }
    }
    Some(store)
}

/// The store a profile's cookies and logins are in.
fn find_store(profile: Profile) -> Option<Retained<AnyObject>> {
    let class = AnyClass::get("WKWebsiteDataStore")?;
    // SAFETY: on the main thread; class methods of WKWebsiteDataStore, the
    // one that is not in every macOS (14 and later) asked for first.
    unsafe {
        match profile {
            Profile::Person => return msg_send_id![class, defaultDataStore],
            Profile::Private => return in_memory(&PRIVATE, class),
            Profile::Agent => {}
        }
        let known: bool = msg_send![class, respondsToSelector: sel!(dataStoreForIdentifier:)];
        if known {
            let alloc: Allocated<AnyObject> = msg_send_id![class!(NSUUID), alloc];
            let id: Option<Retained<AnyObject>> = msg_send_id![alloc, initWithUUIDString: &*nsstring(AGENT_STORE)];
            // A nil identifier would raise.
            if let Some(id) = id {
                let store: Option<Retained<AnyObject>> = msg_send_id![class, dataStoreForIdentifier: &*id];
                if store.is_some() {
                    return store;
                }
            }
        }
        in_memory(&AGENTS, class)
    }
}

/// The store in `kept`, one that writes nothing down; made when there is
/// none.
fn in_memory(kept: &'static Kept, class: &AnyClass) -> Option<Retained<AnyObject>> {
    if let Some(store) = kept.with(|k| k.borrow().clone()) {
        return Some(store);
    }
    // SAFETY: on the main thread; a class method of WKWebsiteDataStore.
    let made: Option<Retained<AnyObject>> = unsafe { msg_send_id![class, nonPersistentDataStore] };
    kept.with(|k| k.borrow_mut().clone_from(&made));
    made
}

/// Lets the private store go once no private view is left.
fn sweep_private() {
    if PRIVATE_VIEWS.get() == 0 {
        let store = PRIVATE.with(|p| p.borrow_mut().take());
        drop(store);
    }
}

/// Removes what `profile`'s store has: cookies and all that sites keep, the
/// cache, or both. Pages that are open keep what they hold in memory.
pub fn clear_data(profile: Profile, cookies_and_site_data: bool, cache: bool) {
    let none_private = profile == Profile::Private && PRIVATE.with(|p| p.borrow().is_none());
    if none_private || !webkit() {
        return;
    }
    let (Some(store), Some(class)) = (data_store(profile), AnyClass::get("WKWebsiteDataStore")) else {
        return;
    };
    // SAFETY: on the main thread; WebKit's and Foundation's messages. The
    // types are a set of strings, and WebKit copies the block, which takes
    // nothing.
    unsafe {
        let all: Retained<AnyObject> = msg_send_id![class, allWebsiteDataTypes];
        let all: Retained<AnyObject> = msg_send_id![&all, allObjects];
        let count: usize = msg_send![&all, count];
        let all = (0..count).filter_map(|i| {
            let kind: Retained<AnyObject> = msg_send_id![&all, objectAtIndex: i];
            ns_text(&kind)
        });
        let types: Retained<AnyObject> = msg_send_id![class!(NSMutableSet), set];
        for kind in data_types(all.collect(), cookies_and_site_data, cache) {
            let _: () = msg_send![&types, addObject: &*nsstring(&kind)];
        }
        let since: Retained<AnyObject> = msg_send_id![class!(NSDate), distantPast];
        // WebKit takes no nil for it.
        let done = RcBlock::new(|| {});
        let _: () = msg_send![&store, removeDataOfTypes: &*types, modifiedSince: &*since, completionHandler: &*done];
    }
}

fn rules_store() -> Option<Retained<AnyObject>> {
    // SAFETY: a class method of WKContentRuleListStore, on the main thread.
    unsafe { msg_send_id![AnyClass::get("WKContentRuleListStore")?, defaultStore] }
}

fn no_rules(identifier: &str, why: &str) {
    push(Event::RulesReady { identifier: identifier.to_string(), result: Err(why.to_string()) });
}

/// Gets the content rules `json` ready, from what WebKit compiled earlier
/// under `identifier` when it has that: other rules need another identifier.
/// `Event::RulesReady` follows. The views that asked for rules (see
/// `Browser::rules`) have these from then on, in place of the ones before.
pub fn rules_compile(identifier: &str, json: &str) {
    if !webkit() {
        return no_rules(identifier, "WebKit cannot be had");
    }
    let Some(store) = rules_store() else {
        return no_rules(identifier, "WebKit has no place for content rules");
    };
    let (name, json, to) = (identifier.to_string(), json.to_string(), store.clone());
    let found = RcBlock::new(move |list: *mut AnyObject, _error: *mut AnyObject| {
        // SAFETY: WebKit passes a WKContentRuleList or nil.
        match unsafe { Retained::retain(list) } {
            Some(list) => use_rules(&name, list),
            None => compile(&to, &name, &json),
        }
    });
    // SAFETY: on the main thread, where WebKit calls back; it copies the
    // block, whose two arguments are objects.
    unsafe {
        let _: () = msg_send![&store, lookUpContentRuleListForIdentifier: &*nsstring(identifier), completionHandler: &*found];
    }
}

fn compile(store: &AnyObject, identifier: &str, json: &str) {
    let name = identifier.to_string();
    let made = RcBlock::new(move |list: *mut AnyObject, error: *mut AnyObject| {
        // SAFETY: WebKit passes the list or an NSError, the other nil.
        unsafe {
            match Retained::retain(list) {
                Some(list) => use_rules(&name, list),
                None => no_rules(&name, &error.as_ref().map(|e| rules_error(e)).unwrap_or_default()),
            }
        }
    });
    // SAFETY: as in `rules_compile`.
    unsafe {
        let _: () = msg_send![
            store,
            compileContentRuleListForIdentifier: &*nsstring(identifier),
            encodedContentRuleList: &*nsstring(json),
            completionHandler: &*made
        ];
    }
}

/// Why rules did not compile. WebKit leaves its words for it where a help
/// anchor would be; the error's own text is only a number.
unsafe fn rules_error(error: &AnyObject) -> String {
    // SAFETY: the caller passes an NSError; what is there is read as text
    // only when it is.
    unsafe {
        let why: Option<Retained<AnyObject>> = msg_send_id![error, helpAnchor];
        why.and_then(|why| ns_text(&why)).filter(|why| !why.is_empty()).unwrap_or_else(|| error_text(error))
    }
}

/// Gives `list` to the views that want rules, in place of the one before.
fn use_rules(identifier: &str, list: Retained<AnyObject>) {
    let old = RULES.with(|r| r.borrow_mut().replace(list.clone()));
    let views: Vec<usize> = VIEWS.with(|v| v.borrow().iter().filter(|(_, e)| e.rules).map(|(&view, _)| view).collect());
    for view in views {
        // SAFETY: a view in `VIEWS` is alive; this is the main thread.
        if let Some(view) = unsafe { (view as *const AnyObject).as_ref() } {
            if let Some(old) = &old {
                give_rules(view, old, false);
            }
            give_rules(view, &list, true);
        }
    }
    push(Event::RulesReady { identifier: identifier.to_string(), result: Ok(()) });
}

fn give_rules(view: &AnyObject, list: &AnyObject, on: bool) {
    // SAFETY: on the main thread; `view` is a WKWebView, whose configuration
    // is a copy with the same controller, and `list` a WKContentRuleList.
    unsafe {
        let config: Retained<AnyObject> = msg_send_id![view, configuration];
        let controller: Retained<AnyObject> = msg_send_id![&config, userContentController];
        if on {
            let _: () = msg_send![&controller, addContentRuleList: list];
        } else {
            let _: () = msg_send![&controller, removeContentRuleList: list];
        }
    }
}

/// Keeps `handler` for the app to answer and tells it with the event made of
/// the pane and the number; refuses when `asks` says the app does not answer
/// for this, or the view was let go.
fn ask(view: *const AnyObject, asks: impl FnOnce(&Entry) -> bool, handler: Handler, event: impl FnOnce(u64, u64) -> Event) {
    let Some(pane) = entry(view, |e| asks(e).then_some(e.pane)).flatten() else {
        return handler.refuse();
    };
    // Asked in NyX's window, which the page may cover with the whole screen.
    // WebKit ends that itself for a dialog.
    let covers = matches!(handler, Handler::Permit(_) | Handler::Notify(_) | Handler::Files { .. });
    let id = next_id();
    WAITING.with(|w| w.borrow_mut().insert(id, Waiting { view: view as usize, pane, asked: Instant::now(), handler }));
    push(event(pane, id));
    if covers {
        leave_full(view);
    }
}

/// Takes the handler of question `id` when it is one `fits` names. Another
/// kind's stays.
fn answered(id: u64, fits: impl FnOnce(&Handler) -> bool) -> Option<Handler> {
    WAITING.with(|w| {
        let mut waiting = w.borrow_mut();
        if !waiting.get(&id).is_some_and(|w| fits(&w.handler)) {
            return None;
        }
        waiting.remove(&id).map(|w| w.handler)
    })
}

/// Says no to all a view's page asked. `tell`: the app hears of each.
fn withdraw(view: *const AnyObject, tell: bool) {
    let view = view as usize;
    // Taken out first: a handler may come back here.
    let gone: Vec<(u64, Waiting)> = WAITING.with(|w| w.borrow_mut().extract_if(|_, w| w.view == view).collect());
    for (id, waiting) in gone {
        waiting.handler.refuse();
        if tell {
            push(Event::Withdrawn { pane: waiting.pane, id });
        }
    }
}

/// Answers an `Event::PermissionAsked`, once. False when `id` waits for no
/// such answer (any more).
pub fn permission_answer(id: u64, allow: bool) -> bool {
    match answered(id, |h| matches!(h, Handler::Permit(_) | Handler::Notify(_))) {
        Some(Handler::Permit(done)) => done.call((if allow { GRANT } else { DENY },)),
        Some(Handler::Notify(done)) => done.call((Bool::new(allow),)),
        _ => return false,
    }
    true
}

/// Answers an `Event::DialogAsked`, once. False as in `permission_answer`.
pub fn dialog_answer(id: u64, answer: Answer) -> bool {
    if super::chrome::dialog_answer(id, &answer) {
        return true;
    }
    let now = Instant::now();
    let since = WAITING.with(|w| w.borrow().get(&id).map(|w| (w.view, w.asked)));
    let handler = answered(id, |h| matches!(h, Handler::Alert(_) | Handler::Confirm(_) | Handler::Prompt(_) | Handler::Leave { .. }));
    // One answered at once held nothing up, or a page that asks without end
    // would never count as one that hangs.
    if let Some((view, _)) = since.filter(|(_, asked)| handler.is_some() && now.saturating_duration_since(*asked) >= STOOD) {
        entry(view as *const AnyObject, |e| e.freed = Some(now));
    }
    match handler {
        Some(Handler::Leave { done, view, frame, ours }) => {
            let leaves = answer != Answer::Cancel;
            let view = view as *const AnyObject;
            // The pass is let go only out here: it holds an object.
            let _over = if leaves || frame { None } else { entry(view, |e| stays(e, ours)).flatten() };
            done.call((Bool::new(leaves),));
            if !leaves {
                changed(view);
            }
        }
        Some(Handler::Alert(done)) => done.call(()),
        Some(Handler::Confirm(done)) => done.call((Bool::new(answer != Answer::Cancel),)),
        Some(Handler::Prompt(done)) => {
            let text = match answer {
                Answer::Ok => Some(nsstring("")),
                Answer::Text(text) => Some(nsstring(&text)),
                Answer::Cancel => None,
            };
            done.call((text.as_ref().map_or(std::ptr::null_mut(), |t| Retained::as_ptr(t).cast_mut()),));
        }
        _ => return false,
    }
    true
}

/// The page is not left after all: no load is under way. `ours`: it was to be
/// left for a load of NyX's; else one of those that comes next goes on.
fn stays(entry: &mut Entry, ours: bool) -> Option<Pass> {
    if !ours && entry.pass.is_some() {
        return None;
    }
    entry.stayed = true;
    entry.leaves = false;
    entry.started = None;
    entry.going = None;
    entry.pass.take()
}

/// Answers an `Event::FilesAsked`, once: `None` or no files is Cancel. Only
/// the first counts where one was asked for. False as in `permission_answer`.
pub fn files_answer(id: u64, files: Option<Vec<PathBuf>>) -> bool {
    if super::chrome::files_answer(id, files.as_deref()) {
        return true;
    }
    let Some(Handler::Files { done, many }) = answered(id, |h| matches!(h, Handler::Files { .. })) else {
        return false;
    };
    let files = files.unwrap_or_default();
    let most = if many { files.len() } else { 1 };
    // SAFETY: Foundation's messages; the array is held during the call.
    unsafe {
        let urls: Retained<AnyObject> = msg_send_id![class!(NSMutableArray), array];
        for url in files.iter().take(most).filter_map(|f| file_url(f, f.is_dir())) {
            let _: () = msg_send![&urls, addObject: &*url];
        }
        let count: usize = msg_send![&urls, count];
        done.call((if count == 0 { std::ptr::null_mut() } else { Retained::as_ptr(&urls).cast_mut() },));
    }
    true
}

/// The page of an `Event::PrintAsked` goes on: it is printed, or not to be.
/// False as in `permission_answer`.
pub fn print_over(id: u64) -> bool {
    let view = WAITING.with(|w| w.borrow().get(&id).map(|w| w.view));
    let Some(handler) = answered(id, |h| matches!(h, Handler::Print { .. })) else {
        return false;
    };
    // It could not answer WebKit meanwhile, as in a dialog.
    if let Some(view) = view {
        entry(view as *const AnyObject, |e| e.freed = Some(Instant::now()));
    }
    handler.refuse();
    true
}

/// Has download `id` written to `path`: a name nothing has yet, in a folder
/// that is there. False, and the download waits on, when something is at
/// `path`; false too when `id` waits for no place.
pub fn download_to(id: u64, path: &Path) -> bool {
    if path.symlink_metadata().is_ok() {
        return false;
    }
    if super::chrome::download_to(id, path) {
        return true;
    }
    // SAFETY: Foundation's message; `None` for a path with a zero byte.
    let Some(url) = (unsafe { file_url(path, false) }) else {
        return false;
    };
    let decide = DOWNLOADS.with(|d| {
        let mut downloads = d.borrow_mut();
        let download = downloads.get_mut(&id)?;
        let decide = download.decide.take()?;
        download.to = Some((path.to_path_buf(), SystemTime::now()));
        Some(decide)
    });
    let Some(decide) = decide else {
        return false;
    };
    decide.call((Retained::as_ptr(&url).cast_mut(),));
    true
}

/// Stops download `id`, asked about or under way, and removes what of it was
/// written. No event follows. False when there is no such download.
pub fn download_cancel(id: u64) -> bool {
    if super::chrome::download_cancel(id) {
        return true;
    }
    let Some(download) = DOWNLOADS.with(|d| d.borrow_mut().remove(&id)) else {
        return false;
    };
    end_download(download);
    true
}

/// Stops a download that is off the list.
fn end_download(download: Download) {
    if let Some(decide) = download.decide {
        return decide.call((std::ptr::null_mut(),));
    }
    let to = download.to;
    let done = RcBlock::new(move |_resume: *mut AnyObject| {
        if let Some((path, asked)) = &to {
            remove_partial(path, *asked);
        }
    });
    // SAFETY: a WKDownload, on the main thread; WebKit copies the block,
    // which takes an NSData or nil.
    unsafe {
        let _: () = msg_send![&download.object, cancel: &*done];
    }
}

/// How much of download `id` is there, and of how much when that is known,
/// in bytes. `None` once it is over.
pub fn download_progress(id: u64) -> Option<(u64, Option<u64>)> {
    if let Some(done) = super::chrome::download_progress(id) {
        return done;
    }
    let object = DOWNLOADS.with(|d| d.borrow().get(&id).map(|d| d.object.clone()))?;
    // SAFETY: a WKDownload, on the main thread; its progress is an
    // NSProgress.
    unsafe {
        let progress: Option<Retained<AnyObject>> = msg_send_id![&object, progress];
        let progress = progress?;
        let done: i64 = msg_send![&progress, completedUnitCount];
        let total: i64 = msg_send![&progress, totalUnitCount];
        Some((done.max(0) as u64, (total > 0).then_some(total as u64)))
    }
}

/// Removes the piece of a file a download left at `path`: only what was made
/// after the download was sent there, when nothing had that name.
fn remove_partial(path: &Path, asked: SystemTime) {
    let ours = path.symlink_metadata().is_ok_and(|m| m.is_file() && m.created().is_ok_and(|at| at >= asked));
    if ours {
        let _ = std::fs::remove_file(path);
    }
}

/// The number of the download `object` is.
fn download_id(object: *const AnyObject) -> Option<u64> {
    DOWNLOADS.with(|d| d.borrow().iter().find(|(_, d)| Retained::as_ptr(&d.object) == object).map(|(&id, _)| id))
}

/// Takes the download `object` is off the list, with its number.
fn take_download(object: *const AnyObject) -> Option<(u64, Download)> {
    let id = download_id(object)?;
    DOWNLOADS.with(|d| d.borrow_mut().remove(&id)).map(|download| (id, download))
}

/// Stops the downloads of a view let go that were not told where to go:
/// nobody is left to say.
fn drop_unanswered(view: *const AnyObject) {
    let view = view as usize;
    let gone: Vec<Download> =
        DOWNLOADS.with(|d| d.borrow_mut().extract_if(|_, d| d.view == view && d.to.is_none()).map(|(_, d)| d).collect());
    gone.into_iter().for_each(end_download);
}

/// NyX's content world: WebKit gives the same one for the same name.
fn world() -> Option<Retained<AnyObject>> {
    let class = AnyClass::get("WKContentWorld")?;
    // SAFETY: on the main thread; there from macOS 11.
    unsafe { msg_send_id![class, worldWithName: &*nsstring(WORLD)] }
}

/// A web view pages are browsed in, over a pane. Dropping it takes it off
/// the window.
pub struct Browser {
    view: Retained<AnyObject>,
    pane: u64,
    profile: Profile,
    /// Where it is in its superview.
    frame: Cell<Option<Frame>>,
    hidden: Cell<bool>,
}

impl Browser {
    /// A web view for pane `pane` over `content` (the window's content
    /// view), hidden until it has a frame. `None` when WebKit cannot be had
    /// or `content` is in no window.
    pub fn new(content: &AnyObject, pane: u64, profile: Profile) -> Option<Browser> {
        if !webkit() {
            return None;
        }
        let made = Browser::make(content, pane, profile);
        // A private store made for a view that was not.
        sweep_private();
        made
    }

    fn make(content: &AnyObject, pane: u64, profile: Profile) -> Option<Browser> {
        // SAFETY: on the main thread (only the main thread has a content
        // view to give); the messages are WebKit's and AppKit's, with the
        // argument types they declare.
        unsafe {
            let superview: Option<Retained<AnyObject>> = msg_send_id![content, superview];
            let superview = superview?;
            let view_class = view_class()?;
            let delegate = delegate()?;
            let world = world()?;
            let config: Retained<AnyObject> = msg_send_id![AnyClass::get("WKWebViewConfiguration")?, new];
            let store = data_store(profile)?;
            let _: () = msg_send![&config, setWebsiteDataStore: &*store];
            let name = nsstring(&agent_suffix(safari_version().as_deref()));
            let _: () = msg_send![&config, setApplicationNameForUserAgent: &*name];
            let prefs: Retained<AnyObject> = msg_send_id![&config, preferences];
            // A window only from something the person or NyX did.
            let _: () = msg_send![&prefs, setJavaScriptCanOpenWindowsAutomatically: Bool::NO];
            as_fast_as_the_screen(&prefs);
            // Sound waits for a click, as in Safari.
            let _: () = msg_send![&config, setMediaTypesRequiringUserActionForPlayback: AUDIO];
            let controller: Retained<AnyObject> = msg_send_id![&config, userContentController];
            let source = nsstring(crate::pagescript::SOURCE);
            let alloc: Allocated<AnyObject> = msg_send_id![AnyClass::get("WKUserScript")?, alloc];
            let script: Retained<AnyObject> = msg_send_id![
                alloc,
                initWithSource: &*source,
                injectionTime: AT_DOCUMENT_START,
                forMainFrameOnly: Bool::YES,
                inContentWorld: &*world
            ];
            let _: () = msg_send![&controller, addUserScript: &*script];
            let _: () = msg_send![&controller, addScriptMessageHandler: &*delegate, contentWorld: &*world, name: &*nsstring(TELLS)];
            let alloc: Allocated<AnyObject> = msg_send_id![view_class, alloc];
            let view: Retained<AnyObject> = msg_send_id![alloc, initWithFrame: Frame::default(), configuration: &*config];
            let key = Retained::as_ptr(&view) as usize;
            let entry = Entry {
                pane,
                watched: None,
                host: None,
                url: String::new(),
                started: None,
                going: None,
                pages: 0,
                refreshes: false,
                lost: false,
                form: None,
                hosts: None,
                pass: None,
                deaths: Vec::new(),
                dead: false,
                downloads: false,
                permissions: false,
                dialogs: false,
                rules: false,
                search: 0,
                under: None,
                composing: false,
                stayed: false,
                leaves: false,
                ours: false,
                asked: None,
                hangs: false,
                freed: None,
                ended: false,
                forms: Forms::default(),
                full: Full::default(),
                loads: Loads::default(),
            };
            VIEWS.with(|v| v.borrow_mut().insert(key, entry));
            may_be_full(&view, true);
            for key in observed(&view) {
                let _: () = msg_send![
                    &view,
                    addObserver: &*delegate,
                    forKeyPath: &*nsstring(key),
                    options: 0usize,
                    context: std::ptr::null_mut::<c_void>()
                ];
            }
            let _: () = msg_send![&view, setNavigationDelegate: &*delegate];
            let _: () = msg_send![&view, setUIDelegate: &*delegate];
            hear_loads(&view, Some(&delegate));
            let _: () = msg_send![&view, setAllowsBackForwardNavigationGestures: Bool::YES];
            let _: () = msg_send![&view, setAllowsMagnification: Bool::YES];
            let _: () = msg_send![&view, setHidden: Bool::YES];
            let _: () = msg_send![&superview, addSubview: &*view, positioned: ABOVE, relativeTo: content];
            if profile == Profile::Private {
                PRIVATE_VIEWS.set(PRIVATE_VIEWS.get() + 1);
            }
            Some(Browser { view, pane, profile, frame: Cell::new(None), hidden: Cell::new(true) })
        }
    }

    /// Puts the view at `frame`, in points from the top left of `content`
    /// (the window's content view), and shows or hides it. Hiding it gives
    /// the keys back to `content` if the page had them.
    /// While the page has the whole screen its view is WebKit's, and stays as
    /// it is: `Event::Returned` says when to place it.
    pub fn place(&self, content: &AnyObject, frame: Option<Frame>) {
        // SAFETY: on the main thread; AppKit's view messages.
        unsafe {
            if has_whole_screen(&self.view) {
                self.frame.set(None);
                return;
            }
            if place_view(&self.view, content, frame, &self.frame, &self.hidden) {
                self.give_keys(content);
                let _: () = msg_send![&self.view, setHidden: Bool::YES];
            }
        }
    }

    /// Shown now (placed and not hidden).
    pub fn visible(&self) -> bool {
        !self.hidden.get()
    }

    fn entry<T>(&self, f: impl FnOnce(&mut Entry) -> T) -> Option<T> {
        entry(Retained::as_ptr(&self.view), f)
    }

    /// Goes to `url`, whatever the guard says of it (see `guard` for where it
    /// redirects). One the browser does not go
    /// to (`mailto:`, `file:`) is an `Event::Failed`.
    pub fn load(&self, url: &str) {
        let refuse = |why: &str| {
            push(Event::Failed { pane: self.pane, url: url.to_string(), failure: Failure::Other(why.to_string()) });
        };
        // SAFETY: on the main thread; Foundation's and WebKit's messages.
        // `URLWithString:` answers nil for what is not a URL.
        unsafe {
            let address: Option<Retained<AnyObject>> = msg_send_id![class!(NSURL), URLWithString: &*nsstring(url)];
            let Some(address) = address else {
                return refuse("This is not an address");
            };
            let text = url_parts(Retained::as_ptr(&address).cast_mut()).map(|(text, _)| text).unwrap_or_default();
            if !is_web(&text) {
                return refuse("Only web pages open here");
            }
            let request: Retained<AnyObject> = msg_send_id![class!(NSURLRequest), requestWithURL: &*address];
            self.end_hung();
            // Nothing would end the pass of a load that is none.
            let pass = (!is_part_of(&text, &self.state().shown)).then(|| Pass { host: host_of(&text), navigation: None });
            // The one before is let go only out here: it holds an object.
            let _before = self.entry(|e| {
                e.deaths.clear();
                e.stayed = false;
                std::mem::replace(&mut e.pass, pass)
            });
            let navigation: Option<Retained<AnyObject>> = msg_send_id![&self.view, loadRequest: &*request];
            if navigation.is_none() {
                self.entry(|e| e.pass = None);
                return refuse("The page did not start to load");
            }
            self.entry(|e| {
                if let Some(pass) = &mut e.pass {
                    pass.navigation.clone_from(&navigation);
                }
            });
            self.asks(navigation);
        }
    }

    /// Notes the load NyX asks for, to tell it from what the page does.
    fn asks(&self, navigation: Option<Retained<AnyObject>>) {
        // The one before is let go only out here: it holds an object.
        let _before = self.entry(|e| std::mem::replace(&mut e.asked, navigation));
    }

    /// Goes to `url`, which the page made and wanted a window for: its own
    /// doing, so it is asked about as such.
    pub fn load_made(&self, url: &str) {
        // SAFETY: as in `load`.
        unsafe {
            let address: Option<Retained<AnyObject>> = msg_send_id![class!(NSURL), URLWithString: &*nsstring(url)];
            if let Some(address) = address {
                let request: Retained<AnyObject> = msg_send_id![class!(NSURLRequest), requestWithURL: &*address];
                let _: Option<Retained<AnyObject>> = msg_send_id![&self.view, loadRequest: &*request];
            }
        }
    }

    /// Ends the process of a page that hangs, before the person goes on from
    /// it. Not while an agent drives: what is typed in the page is lost.
    fn end_hung(&self) {
        // SAFETY: on the main thread; WebKit's own message, asked for first.
        // It takes and answers nothing, and tells `content_died`.
        unsafe {
            let known: bool = msg_send![&self.view, respondsToSelector: sel!(_killWebContentProcessAndResetState)];
            if known && self.entry(|e| ends(e, Instant::now())) == Some(true) {
                let _: () = msg_send![&self.view, _killWebContentProcessAndResetState];
            }
        }
    }

    pub fn back(&self) {
        // SAFETY: on the main thread; nil when there is nowhere to go.
        unsafe {
            self.asks(msg_send_id![&self.view, goBack]);
        }
    }

    pub fn forward(&self) {
        // SAFETY: as in `back`.
        unsafe {
            self.asks(msg_send_id![&self.view, goForward]);
        }
    }

    pub fn reload(&self) {
        self.end_hung();
        self.entry(|e| e.deaths.clear());
        // SAFETY: as in `back`.
        let navigation: Option<Retained<AnyObject>> = unsafe { msg_send_id![&self.view, reload] };
        self.entry(|e| e.forms.reloads = navigation.is_some());
        self.asks(navigation);
    }

    pub fn stop(&self) {
        // SAFETY: on the main thread.
        unsafe {
            let _: () = msg_send![&self.view, stopLoading];
        }
        // WebKit tells nothing of one that had not begun.
        self.entry(|e| e.going = None);
        changed(Retained::as_ptr(&self.view));
    }

    /// What the page is at now, read from the view.
    pub fn state(&self) -> State {
        // SAFETY: on the main thread; properties of WKWebView, with the
        // types it declares.
        unsafe {
            let url = view_url(&self.view);
            let title: Option<Retained<AnyObject>> = msg_send_id![&self.view, title];
            let loading: bool = msg_send![&self.view, isLoading];
            let progress: f64 = msg_send![&self.view, estimatedProgress];
            let can_back: bool = msg_send![&self.view, canGoBack];
            let can_forward: bool = msg_send![&self.view, canGoForward];
            let list: Option<Retained<AnyObject>> = msg_send_id![&self.view, backForwardList];
            let before: Option<Retained<AnyObject>> = list.as_ref().and_then(|l| msg_send_id![l, backList]);
            let behind: usize = before.map_or(0, |b| msg_send![&b, count]);
            let item: Option<Retained<AnyObject>> = list.and_then(|l| msg_send_id![&l, currentItem]);
            let item = item.and_then(|item| {
                let url: *mut AnyObject = msg_send![&item, URL];
                url_parts(url).map(|(text, _)| text)
            });
            let (ours, stayed, at) = self.entry(|e| (e.pass.is_some(), e.stayed, e.url.clone())).unwrap_or_default();
            let shown = shown_url(url.clone(), false, loading, item.clone(), &at);
            let url = shown_url(url, ours, loading, item, &at);
            // The address of the page that is there is already the one shown.
            let (loading, progress) = if stayed { (false, 1.0) } else { (loading, progress) };
            let only_secure: bool = msg_send![&self.view, hasOnlySecureContent];
            let secure = only_secure && url_scheme(&url) == "https";
            let leaving = self.entry(|e| e.going.as_ref().is_some_and(|g| g.is_under_way(Instant::now()))) == Some(true);
            State {
                fetching: self.fetching(),
                url,
                shown,
                title: title.and_then(|t| ns_text(&t)).unwrap_or_default(),
                loading,
                leaving,
                progress: progress.clamp(0.0, 1.0),
                can_back,
                can_forward,
                behind,
                secure,
            }
        }
    }

    /// What the page fetches now.
    pub fn fetching(&self) -> Fetching {
        self.entry(|e| e.loads.now(Instant::now())).unwrap_or_default()
    }

    /// The person chose to stay, and it was the page that was to be left, not
    /// a frame in it: false when not. Not for a view that is to go somewhere
    /// else at once.
    pub fn rests(&self) -> bool {
        if self.entry(|e| e.stayed) != Some(true) {
            return false;
        }
        if self.is_loading() {
            let view = Retained::as_ptr(&self.view);
            run(&self.view, AT_REST, false, move |_| changed(view));
        }
        true
    }

    fn is_loading(&self) -> bool {
        // SAFETY: on the main thread; a BOOL.
        unsafe { msg_send![&self.view, isLoading] }
    }

    /// Runs `script` in NyX's content world; the answer comes as
    /// `Event::Evaluated`: its text, or an empty one for a value that is
    /// not a string. `gesture`: the page may do what it may after a click of
    /// the person; WebKit's public call always lets it.
    pub fn eval(&self, tag: u64, script: &str, gesture: bool) {
        let pane = self.pane;
        if gesture {
            // An agent's click: what comes of it is not the person's.
            self.entry(|e| e.full.by_person = false);
        }
        run_on(self.view.clone(), script, gesture, Box::new(move |result| push(Event::Evaluated { pane, tag, result })));
    }

    /// Takes a picture of the visible page: it comes as `Event::Shot`.
    pub fn shot(&self, tag: u64) {
        let pane = self.pane;
        // The page does this before it draws the picture.
        run(&self.view, CURRENT, false, |_| ());
        // SAFETY: on the main thread; the image is an NSImage or nil.
        unsafe {
            snapshot(&self.view, move |image| {
                push(Event::Shot { pane, tag, png: image.and_then(|image| png_data(image)) });
            });
        }
    }

    /// Watches what is in view until it changed and came to rest, or until
    /// `unwatch`: `Event::Moved` with this tag. WebKit tells of nothing it
    /// draws, so pictures are taken, and only while somebody waits.
    pub fn watch(&self, tag: u64, wait: Wait) {
        let view = Retained::as_ptr(&self.view) as usize;
        let pane = self.pane;
        self.entry(|e| e.watched = Some(tag));
        let looks = move || {
            let mut rest = wait.begin(Tolerance::EXACT);
            let (mut before, mut image) = (Vec::new(), Image::default());
            let ticks = [LOOKS - LOOKS / 8, LOOKS + LOOKS / 8];
            // Not at an even pace, or what turns at the same one would stand
            // still.
            for tick in ticks.into_iter().cycle() {
                let began = Instant::now();
                let (tx, rx) = mpsc::channel();
                on_main(move || look(view, tag, tx));
                match rx.recv() {
                    Ok(Some(frame)) => {
                        let now = Instant::now();
                        let moved = if frame.bytes == before {
                            None
                        } else {
                            let read = frame.read(&mut image);
                            before = frame.bytes;
                            if read { rest.push(&image, now) } else { None }
                        };
                        if let Some(moved) = moved.or_else(|| rest.take(now)) {
                            return on_main(move || {
                                if entry(view as *const AnyObject, |e| e.watched.take_if(|t| *t == tag)).flatten().is_some() {
                                    push(Event::Moved { pane, tag, moved });
                                }
                            });
                        }
                    }
                    // It could not be taken this once.
                    Ok(None) => {}
                    // Nobody waits any more, or the view is gone.
                    Err(_) => return,
                }
                std::thread::sleep(tick.saturating_sub(began.elapsed()));
            }
        };
        let _ = std::thread::Builder::new().name("nyx-web-looks".into()).spawn(looks);
    }

    pub fn unwatch(&self) {
        self.entry(|e| e.watched = None);
    }

    /// `Some(hosts)`: a main-frame navigation the page starts to a host
    /// that is neither the page's own nor in `hosts` is cancelled and
    /// reported as `Event::Blocked`. So is a server's redirect, also of a
    /// `load`, to a host that is neither the one the navigation started for
    /// nor in `hosts`. The address given to `load` always passes. `None`:
    /// no guard. Under a guard the page does not get the whole screen.
    pub fn guard(&self, hosts: Option<&[String]>) {
        self.entry(|e| e.hosts = hosts.map(<[String]>::to_vec));
        may_be_full(&self.view, hosts.is_none());
        if hosts.is_some() {
            self.leave_full();
        }
    }

    /// The page has the whole screen, or is on its way there or back.
    pub fn is_full(&self) -> bool {
        has_whole_screen(&self.view)
    }

    /// The page gives the whole screen back, if it has it: `Event::Returned`
    /// follows.
    pub fn leave_full(&self) {
        leave_full(Retained::as_ptr(&self.view));
    }

    /// The one form the page may send while there is a guard: where it goes.
    /// A page also sends one to itself before anything is done in it (see
    /// `Forms::may_send`).
    pub fn allow_form(&self, to: Option<&str>) {
        self.entry(|e| e.form = to.map(str::to_string));
    }

    /// An agent clicks, types or presses a key in the page next, or the person
    /// is asked about a form of it: one it sends from then on may come of that.
    pub fn acts(&self) {
        self.entry(|e| e.forms.acted = true);
    }

    /// The same for a click in a frame of the page's site.
    pub fn acts_inside(&self) {
        self.entry(|e| e.forms.inside = true);
    }

    /// Makes the page take the keys. Does nothing while it is hidden: keys
    /// must not go where nobody sees them.
    pub fn take_keys(&self) {
        if !self.visible() {
            return;
        }
        // SAFETY: on the main thread; a view may be made its own window's
        // first responder.
        unsafe {
            let window: Option<Retained<AnyObject>> = msg_send_id![&self.view, window];
            if let Some(window) = window {
                let _: bool = msg_send![&window, makeFirstResponder: &*self.view];
            }
        }
        run(&self.view, PUT_CARET, false, |_| {});
        keys_move();
    }

    /// Gives the keys back to `content` (the window's content view) if the
    /// page has them; `take_keys` finds the caret where it was (see
    /// `resign_keys`).
    pub fn give_keys(&self, content: &AnyObject) {
        if self.has_keys() {
            release_keys(content);
        }
    }

    pub fn has_keys(&self) -> bool {
        holds_keys(&self.view)
    }

    /// Zooms the page; 1 is its own size.
    pub fn set_zoom(&self, zoom: f64) {
        // SAFETY: on the main thread; `pageZoom` is there from macOS 11.
        unsafe {
            let _: () = msg_send![&self.view, setPageZoom: zoom];
        }
    }

    /// Undoes what two fingers on the trackpad zoomed, which `set_zoom` does
    /// not know of.
    pub fn unpinch(&self) {
        // SAFETY: on the main thread; a CGFloat.
        unsafe {
            let _: () = msg_send![&self.view, setMagnification: 1.0f64];
        }
    }

    /// The host of the page that is there, as hosts are compared: without
    /// `www.`. Already the new page's at its `Event::Committed`.
    pub fn host(&self) -> Option<String> {
        self.entry(|e| e.host.clone()).flatten()
    }

    /// Opens the system's print panel for the page, as a sheet of its window.
    /// False, and nothing happens, when the page is not to be seen.
    pub fn print(&self) -> bool {
        self.print_frame(None, None)
    }

    /// The same for the page, or the part of it, that asked with
    /// `Event::PrintAsked`: it goes on once the panel is gone. False, and it
    /// waits on, also when the window has such a panel already.
    pub fn print_asked(&self, id: u64) -> bool {
        let frame = WAITING.with(|w| match w.borrow().get(&id).map(|w| &w.handler) {
            Some(Handler::Print { frame, .. }) => Some(frame.clone()),
            _ => None,
        });
        // SAFETY: on the main thread; both answer an object or nil.
        let sheet: Option<Retained<AnyObject>> = unsafe {
            let window: Option<Retained<AnyObject>> = msg_send_id![&self.view, window];
            window.and_then(|w| msg_send_id![&w, attachedSheet])
        };
        match frame {
            Some(frame) if sheet.is_none() => self.print_frame(frame.as_deref(), Some(id)),
            _ => false,
        }
    }

    /// The person or an agent goes elsewhere: a page that waits to be printed
    /// would not go.
    pub fn end_prints(&self) {
        let view = Retained::as_ptr(&self.view) as usize;
        let is_one = |w: &Waiting| w.view == view && matches!(w.handler, Handler::Print { .. });
        let ids: Vec<u64> = WAITING.with(|w| w.borrow().iter().filter(|(_, w)| is_one(w)).map(|(&id, _)| id).collect());
        for id in ids {
            print_over(id);
        }
    }

    /// `frame`: the part to print, else all of it. `id`: who waits for the end
    /// (see `print_ended`).
    fn print_frame(&self, frame: Option<&AnyObject>, id: Option<u64>) -> bool {
        if !self.visible() || has_whole_screen(&self.view) {
            return false;
        }
        let delegate = delegate().filter(|_| id.is_some());
        // SAFETY: on the main thread; `printOperationWithPrintInfo:` is there
        // from macOS 11, WebKit's own for a frame is asked for first. When
        // nobody waits for the end, the selector and the context are nil;
        // AppKit holds the operation while it runs.
        unsafe {
            let window: Option<Retained<AnyObject>> = msg_send_id![&self.view, window];
            let Some(window) = window else {
                return false;
            };
            let info: Retained<AnyObject> = msg_send_id![class!(NSPrintInfo), sharedPrintInfo];
            let known: bool = msg_send![&self.view, respondsToSelector: sel!(_printOperationWithPrintInfo:forFrame:)];
            let operation: Option<Retained<AnyObject>> = match frame.filter(|_| known) {
                Some(frame) => msg_send_id![&self.view, _printOperationWithPrintInfo: &*info, forFrame: frame],
                None => msg_send_id![&self.view, printOperationWithPrintInfo: &*info],
            };
            let Some(operation) = operation else {
                return false;
            };
            // WebKit's printing view starts with no size, and AppKit draws
            // nothing of such a one.
            let printed: Option<Retained<AnyObject>> = msg_send_id![&operation, view];
            if let Some(printed) = printed {
                let bounds: Frame = msg_send![&self.view, bounds];
                let _: () = msg_send![&printed, setFrame: bounds];
            }
            let _: () = msg_send![
                &operation,
                runOperationModalForWindow: &*window,
                delegate: delegate.as_ref().map_or(std::ptr::null(), Retained::as_ptr),
                didRunSelector: delegate.as_ref().map(|_| sel!(nyxPrinted:success:context:)),
                contextInfo: id.map_or(std::ptr::null_mut(), |id| id as usize as *mut c_void)
            ];
        }
        true
    }

    /// Selects the next match of `text` after what is selected, or the one
    /// before it, and scrolls to it: letters of either case, from the other
    /// end once there is none left. `Event::Found` follows, but not for a
    /// search that another took the place of.
    pub fn find(&self, text: &str, forward: bool) {
        let pane = self.pane;
        if text.is_empty() {
            self.find_clear();
            return push(Event::Found { pane, text: String::new(), matched: false, at: None, count: Some(0) });
        }
        let search = next_id();
        self.entry(|e| e.search = search);
        let view = Retained::as_ptr(&self.view);
        let sought = text.to_string();
        let done = RcBlock::new(move |result: *mut AnyObject| {
            // SAFETY: WebKit passes a WKFindResult; `matchFound` is a BOOL.
            let matched = !result.is_null() && unsafe { unchecked::<Bool>(result, sel!(matchFound)) }.as_bool();
            if entry(view, |e| e.search) != Some(search) {
                return;
            }
            // SAFETY: a view that has an entry is alive.
            let Some(page) = (unsafe { view.as_ref() }) else {
                return;
            };
            let sought = sought.clone();
            run(page, &count_script(&sought), false, move |counted| {
                if entry(view, |e| e.search) == Some(search) {
                    let (at, count) = matches_of(counted, matched);
                    push(Event::Found { pane, text: sought, matched, at, count });
                }
            });
        });
        // SAFETY: on the main thread; WebKit's messages, there from macOS 11.
        // It copies the block, whose argument is an object.
        unsafe {
            let Some(class) = AnyClass::get("WKFindConfiguration") else {
                return push(Event::Found { pane, text: text.to_string(), matched: false, at: None, count: None });
            };
            let how: Retained<AnyObject> = msg_send_id![class, new];
            let _: () = msg_send![&how, setBackwards: Bool::new(!forward)];
            let _: () = msg_send![&how, setCaseSensitive: Bool::NO];
            let _: () = msg_send![&how, setWraps: Bool::YES];
            let _: () = msg_send![&self.view, findString: &*nsstring(text), withConfiguration: &*how, completionHandler: &*done];
        }
    }

    /// Ends the search: nothing is selected any more, and what is still
    /// looked for is not reported.
    pub fn find_clear(&self) {
        self.entry(|e| e.search = 0);
        run(&self.view, DESELECT, false, |_| {});
    }

    /// Whether the app answers for this page's downloads: each is then an
    /// `Event::DownloadAsked`. Off at first: a link that downloads is an
    /// `Event::Refused`, a file that cannot be shown an `Event::Failed`.
    pub fn downloads(&self, on: bool) {
        self.entry(|e| e.downloads = on);
    }

    /// Whether the app answers for the camera and the like: each is then an
    /// `Event::PermissionAsked`. Off at first: refused, and nobody is told.
    pub fn permissions(&self, ask: bool) {
        self.entry(|e| e.permissions = ask);
    }

    /// `auto`, as it is at first: dialogs are answered at once (an alert is
    /// done with, the others are cancelled) and no files are chosen, as for a
    /// page an agent drives. Otherwise each is an `Event::DialogAsked` or an
    /// `Event::FilesAsked`. What is already asked still waits.
    pub fn dialogs(&self, auto: bool) {
        self.entry(|e| e.dialogs = !auto);
    }

    /// Where the page is, for `restore_state` at another launch: the history,
    /// how far it is scrolled, what is typed in it. `None` for a private
    /// page, a view with no page, a WebKit that does not tell, or one that
    /// would tell the address the page was not left for.
    pub fn state_bytes(&self) -> Option<Vec<u8>> {
        if self.profile == Profile::Private || (self.entry(|e| e.stayed) == Some(true) && self.is_loading()) {
            return None;
        }
        // SAFETY: on the main thread; `interactionState` (macOS 12) is asked
        // for first, and may be any object: `archive` takes only an NSData.
        unsafe {
            let known: bool = msg_send![&self.view, respondsToSelector: sel!(interactionState)];
            if !known || view_url(&self.view).is_empty() {
                return None;
            }
            let state: Option<Retained<AnyObject>> = msg_send_id![&self.view, interactionState];
            archive(&*state?)
        }
    }

    /// The page's process ended, and no page came after it.
    pub fn is_dead(&self) -> bool {
        self.entry(|e| e.dead).unwrap_or(false)
    }

    /// Puts back what `state_bytes` gave and loads the page it was at, under
    /// the guard there is. False when it is not such, or has no page: the
    /// view is then as it was.
    pub fn restore_state(&self, bytes: &[u8]) -> bool {
        // SAFETY: on the main thread; the setter is asked for first. WebKit
        // checks the data itself, and leaves the view alone when it is none
        // of its own.
        unsafe {
            let known: bool = msg_send![&self.view, respondsToSelector: sel!(setInteractionState:)];
            let Some(state) = unarchive(bytes).filter(|_| known) else {
                return false;
            };
            self.entry(|e| e.deaths.clear());
            let _: () = msg_send![&self.view, setInteractionState: &*state];
            let list: Option<Retained<AnyObject>> = msg_send_id![&self.view, backForwardList];
            let item: Option<Retained<AnyObject>> = list.and_then(|l| msg_send_id![&l, currentItem]);
            item.is_some()
        }
    }

    /// The page's HTML as it is now, scripts' changes and all, as an
    /// `Event::Evaluated` with this tag: at most 5 MB of it.
    pub fn source(&self, tag: u64) {
        let pane = self.pane;
        run(&self.view, &source_script(), false, move |html| {
            push(Event::Evaluated { pane, tag, result: html.map(|html| cut(html, MAX_SOURCE)) });
        });
    }

    /// Lets WebKit's inspector look at the page, which adds Inspect Element
    /// to its menu, or not, which closes an open one. False when WebKit
    /// cannot be told.
    pub fn set_inspectable(&self, on: bool) -> bool {
        // SAFETY: on the main thread; both setters take a BOOL and all
        // messages are asked for first. The first setter alone lets only
        // Safari look: an inspector in the app needs WebKit's own.
        unsafe {
            if !on
                && let Some(inspector) = self.inspector()
                && msg_send![&inspector, respondsToSelector: sel!(close)]
            {
                let _: () = msg_send![&inspector, close];
            }
            let known: bool = msg_send![&self.view, respondsToSelector: sel!(setInspectable:)];
            if known {
                let _: () = msg_send![&self.view, setInspectable: Bool::new(on)];
            }
            let config: Retained<AnyObject> = msg_send_id![&self.view, configuration];
            let prefs: Retained<AnyObject> = msg_send_id![&config, preferences];
            let known: bool = msg_send![&prefs, respondsToSelector: sel!(_setDeveloperExtrasEnabled:)];
            if known {
                let _: () = msg_send![&prefs, _setDeveloperExtrasEnabled: Bool::new(on)];
            }
            known
        }
    }

    /// WebKit's own object for the page's inspector, open or not.
    fn inspector(&self) -> Option<Retained<AnyObject>> {
        // SAFETY: on the main thread; the message is asked for first and
        // answers an object or nil.
        unsafe {
            let known: bool = msg_send![&self.view, respondsToSelector: sel!(_inspector)];
            if known { msg_send_id![&self.view, _inspector] } else { None }
        }
    }

    /// Opens WebKit's inspector on the page, after `set_inspectable(true)`,
    /// in a window of its own, or brings it to the front. The window comes a
    /// moment later. False when WebKit does not open one.
    pub fn inspect(&self) -> bool {
        let Some(inspector) = self.inspector() else {
            return false;
        };
        // SAFETY: on the main thread; WebKit's own messages, each asked for
        // first. `show` takes and answers nothing, `isConnected` is a BOOL.
        // The defaults registered are not written anywhere.
        unsafe {
            let known: bool = msg_send![&inspector, respondsToSelector: sel!(show)];
            if !known {
                return false;
            }
            // Else the first one opens in NyX's window (see `undock`).
            let defaults: Retained<AnyObject> = msg_send_id![class!(NSUserDefaults), standardUserDefaults];
            let no: Retained<AnyObject> = msg_send_id![class!(NSNumber), numberWithBool: Bool::NO];
            let start: Retained<AnyObject> =
                msg_send_id![class!(NSDictionary), dictionaryWithObject: &*no, forKey: &*nsstring(STARTS_DOCKED)];
            let _: () = msg_send![&defaults, registerDefaults: &*start];
            let _: () = msg_send![&inspector, show];
            // `show` does nothing, and says nothing, when WebKit refuses.
            let known: bool = msg_send![&inspector, respondsToSelector: sel!(isConnected)];
            !known || msg_send![&inspector, isConnected]
        }
    }

    /// Puts an inspector that is docked in the page's window (its own button
    /// does that) in a window of its own: WebKit would share the whole NyX
    /// window out between it and the page. True when it stays and has the
    /// window's keys.
    pub fn undock(&self) -> bool {
        // It gets no other frame while it has the whole screen.
        if has_whole_screen(&self.view) {
            return false;
        }
        let Some(inspector) = self.inspector() else {
            return false;
        };
        // SAFETY: on the main thread; WebKit's own messages, each asked for
        // first. `inspectorWebView` is a view or nil.
        unsafe {
            let known: bool = msg_send![&inspector, respondsToSelector: sel!(inspectorWebView)];
            if !known {
                return false;
            }
            let view: Option<Retained<AnyObject>> = msg_send_id![&inspector, inspectorWebView];
            let Some(view) = view else {
                return false;
            };
            let its: Option<Retained<AnyObject>> = msg_send_id![&view, window];
            let ours: Option<Retained<AnyObject>> = msg_send_id![&self.view, window];
            if its.is_none() || its.map(|w| Retained::as_ptr(&w)) != ours.map(|w| Retained::as_ptr(&w)) {
                return false;
            }
            let known: bool = msg_send![&inspector, respondsToSelector: sel!(detach)];
            if !known {
                return holds_keys(&view);
            }
            let _: () = msg_send![&inspector, detach];
            // WebKit gave the page all of the window.
            if let Some(frame) = self.frame.get() {
                let _: () = msg_send![&self.view, setFrame: frame];
            }
            false
        }
    }

    /// Whether the page is held to the rules of `rules_compile`: at once, or
    /// as soon as they are ready. What is already loaded stays.
    pub fn rules(&self, on: bool) {
        let was = self.entry(|e| std::mem::replace(&mut e.rules, on));
        let list = RULES.with(|r| r.borrow().clone());
        if let Some(list) = list.filter(|_| was == Some(!on)) {
            give_rules(&self.view, &list, on);
        }
    }
}

/// An NSData as the bytes of an archive; `None` for another object.
unsafe fn archive(state: &AnyObject) -> Option<Vec<u8>> {
    // SAFETY: the caller passes a live object. WebKit's is an NSData of a
    // class of its own, so a plain copy is what goes in the archive.
    unsafe {
        let is_data: bool = msg_send![state, isKindOfClass: class!(NSData)];
        if !is_data {
            return None;
        }
        let plain: Retained<AnyObject> = msg_send_id![class!(NSData), dataWithData: state];
        let archive: Option<Retained<AnyObject>> = msg_send_id![
            class!(NSKeyedArchiver),
            archivedDataWithRootObject: &*plain,
            requiringSecureCoding: Bool::YES,
            error: std::ptr::null_mut::<*mut AnyObject>()
        ];
        data_bytes(&*archive?)
    }
}

/// The NSData in an archive `archive` made. Anything else, also bytes that
/// are no archive, is `None`: this message answers nil and does not raise.
fn unarchive(bytes: &[u8]) -> Option<Retained<AnyObject>> {
    // SAFETY: NSData copies the bytes. A string gets past the class asked
    // for, so what comes out is looked at before it is let out.
    unsafe {
        let data: Retained<AnyObject> = msg_send_id![class!(NSData), dataWithBytes: bytes.as_ptr().cast::<c_void>(), length: bytes.len()];
        let kept: Option<Retained<AnyObject>> = msg_send_id![
            class!(NSKeyedUnarchiver),
            unarchivedObjectOfClass: class!(NSData),
            fromData: &*data,
            error: std::ptr::null_mut::<*mut AnyObject>()
        ];
        kept.filter(|kept| msg_send![kept, isKindOfClass: class!(NSData)])
    }
}

/// The bytes of an NSData; `None` when it has none.
unsafe fn data_bytes(data: &AnyObject) -> Option<Vec<u8>> {
    // SAFETY: the caller passes an NSData, held while they are copied.
    unsafe {
        let len: usize = msg_send![data, length];
        let bytes: *const c_void = msg_send![data, bytes];
        (!bytes.is_null() && len > 0).then(|| std::slice::from_raw_parts(bytes.cast::<u8>(), len).to_vec())
    }
}

/// Counts the matches of a text in what can be seen of the page, as WebKit
/// finds them, and which one is selected: `[at, count]`. WebKit does not say
/// either. It does not see into frames and shadow trees, and gives up on a
/// page that takes long. One more than `most` stands for all above it.
const COUNT: &str = r####"((want, most) => {
  // Each character in lower case, and the letter under its marks: a plain
  // letter asked for finds one with marks, and not the other way round.
  const bare = new Map([["\u0111", "d"], ["\u00f8", "o"], ["\u0142", "l"], ["\u2018", "'"], ["\u2019", "'"], ["\u201c", '"'], ["\u201d", '"']]);
  const known = new Map();
  const letter = (c) => {
    if (known.has(c)) return known.get(c);
    const low = c.toLowerCase().length === c.length ? c.toLowerCase() : c;
    const base = bare.get(low) || low.normalize("NFD").replace(/[\u0300-\u036f]/g, "");
    const pair = [/['"]/.test(base) ? base : low, base.length === low.length ? base : low];
    known.set(c, pair);
    return pair;
  };
  const fold = (s) => {
    s = s.normalize("NFC").replace(/[\s\u00a0]+/g, " ");
    if (/^[\x00-\x7f]*$/.test(s)) return [s.toLowerCase(), s.toLowerCase()];
    const pairs = Array.from(s, letter);
    return [pairs.map((p) => p[0]).join(""), pairs.map((p) => p[1]).join("")];
  };
  const [exact, plain] = fold(want);
  if (!plain || !document.body) return "[null,0]";
  const until = performance.now() + 300;
  const picked = getSelection();
  const from = picked && picked.rangeCount ? picked.getRangeAt(0) : null;
  const seen = new Map();
  // The block an element's text is in, or null when it cannot be seen.
  const block = (el) => {
    if (seen.has(el)) return seen.get(el);
    const style = getComputedStyle(el);
    const shown = el.checkVisibility ? el.checkVisibility({ visibilityProperty: true }) : style.visibility === "visible" && el.getClientRects().length > 0;
    let at = el;
    while (at.parentElement && /^(inline|contents)$/.test(getComputedStyle(at).display)) at = at.parentElement;
    seen.set(el, shown ? at : null);
    return shown ? at : null;
  };
  let text = "", marked = "", last = null, start = -1, n = 0;
  const add = ([m, t]) => {
    marked += m;
    text += t;
  };
  const all = NodeFilter.SHOW_TEXT | NodeFilter.SHOW_ELEMENT;
  const walk = document.createTreeWalker(document.body, all, (node) => (node.nodeName === "SELECT" ? NodeFilter.FILTER_REJECT : NodeFilter.FILTER_ACCEPT));
  while (walk.nextNode()) {
    if (++n % 512 === 0 && (performance.now() > until || text.length > 2e7)) return "[null,null]";
    const node = walk.currentNode;
    if (node.nodeType === 1) {
      if (node.nodeName === "BR") add(["\n", "\n"]);
      const typed = node.nodeName === "TEXTAREA" || (node.nodeName === "INPUT" && /^(text|search|url|tel|email|number)$/.test(node.type));
      if (typed && node.value && block(node)) {
        add(["\n", "\n"]);
        // What is selected in a field is, to the page, the place it stands in.
        const inside = from && node === document.activeElement && from.startContainer.childNodes[from.startOffset] === node;
        if (inside && node.selectionStart !== null) start = text.length + fold(node.value.slice(0, node.selectionStart))[1].length;
        add(fold(node.value));
        add(["\n", "\n"]);
      }
      continue;
    }
    const parent = node.parentElement;
    if (!parent || parent.nodeName === "TEXTAREA") continue;
    const here = block(parent);
    if (!here) continue;
    if (here !== last) add(["\n", "\n"]);
    last = here;
    if (from && from.startContainer === node) start = text.length + fold(node.data.slice(0, from.startOffset))[1].length;
    add(fold(node.data));
  }
  const fits = (i) => {
    for (let k = 0; k < plain.length; k++) if (exact[k] !== plain[k] && marked[i + k] !== exact[k]) return false;
    return true;
  };
  let count = 0, at = null;
  for (let i = text.indexOf(plain); i >= 0 && count <= most; ) {
    const hit = fits(i);
    if (hit) count++;
    if (hit && i === start && count <= most) at = count;
    i = text.indexOf(plain, i + (hit ? plain.length : 1));
  }
  return JSON.stringify([at, count]);
})"####;

pub(super) fn count_script(text: &str) -> String {
    format!("{COUNT}({}, {MOST_COUNTED})", serde_json::Value::from(text))
}

/// What `COUNT` answered, unless WebKit found otherwise: then a match is
/// where the script does not look, and its count is wrong.
pub(super) fn matches_of(counted: Result<String, String>, matched: bool) -> (Option<u32>, Option<u32>) {
    let (at, count): (Option<u32>, Option<u32>) =
        counted.ok().and_then(|json| serde_json::from_str(&json).ok()).unwrap_or_default();
    if count.is_some_and(|n| (n > 0) == matched) { (at, count) } else { (None, None) }
}

const SOURCE_OF: &str = r#"((most) => {
  const type = document.doctype ? new XMLSerializer().serializeToString(document.doctype) + "\n" : "";
  const html = (type + (document.documentElement?.outerHTML ?? "")).slice(0, most);
  // Half a character would leave no text at all.
  return html.toWellFormed ? html.toWellFormed() : html.replace(/[\ud800-\udbff]$/, "");
})"#;

pub(super) fn source_script() -> String {
    format!("{SOURCE_OF}({MAX_SOURCE})")
}

impl Drop for Browser {
    fn drop(&mut self) {
        let view = Retained::as_ptr(&self.view);
        let entry = VIEWS.with(|v| v.borrow_mut().remove(&(view as usize)));
        drop(entry);
        withdraw(view, false);
        drop_unanswered(view);
        // SAFETY: on the main thread, where web views are made and kept.
        unsafe {
            // Taken off the window with the keys, it would leave them with
            // no view at all.
            if self.has_keys() {
                let content = content_of(&self.view);
                if let Some(content) = content {
                    release_keys(&content);
                }
            }
            let _: () = msg_send![&self.view, stopLoading];
            let _: () = msg_send![&self.view, setNavigationDelegate: std::ptr::null::<AnyObject>()];
            let _: () = msg_send![&self.view, setUIDelegate: std::ptr::null::<AnyObject>()];
            hear_loads(&self.view, None);
            let state: isize = msg_send![&self.view, fullscreenState];
            if state == NOT_FULL {
                stop_observing(&self.view);
                let _: () = msg_send![&self.view, removeFromSuperview];
            } else {
                // Taken away now, it would leave a black screen behind, or
                // WebKit would put it back in NyX's window (see
                // `view_changed`).
                LEAVING.with(|l| l.borrow_mut().push(self.view.clone()));
                if state == FULL {
                    end_full(&self.view);
                }
            }
        }
        if self.profile == Profile::Private {
            PRIVATE_VIEWS.set(PRIVATE_VIEWS.get().saturating_sub(1));
            sweep_private();
        }
    }
}

/// Runs `script` in NyX's content world of the page in `view`, and hands
/// what `Browser::eval` answers to `then`.
fn run(view: &AnyObject, script: &str, gesture: bool, then: impl FnOnce(Result<String, String>) + 'static) {
    let Some(world) = world() else {
        return then(Err("WebKit has no content worlds".into()));
    };
    let then = Cell::new(Some(then));
    let done = RcBlock::new(move |value: *mut AnyObject, error: *mut AnyObject| {
        // SAFETY: WebKit passes the script's value and an NSError, either
        // of them nil, alive during the call.
        let result = unsafe {
            match error.as_ref() {
                Some(error) => Err(error_text(error)),
                None => Ok(value.as_ref().and_then(ns_text).unwrap_or_default()),
            }
        };
        if let Some(then) = then.take() {
            then(result);
        }
    });
    // SAFETY: on the main thread; a nil frame is the main one, and WebKit
    // copies the block, whose two arguments are objects.
    unsafe {
        let quiet = sel!(_evaluateJavaScript:withSourceURL:inFrame:inContentWorld:withUserGesture:completionHandler:);
        let known: bool = !gesture && msg_send![view, respondsToSelector: quiet];
        if known {
            let _: () = msg_send![
                view,
                _evaluateJavaScript: &*nsstring(script),
                withSourceURL: std::ptr::null::<AnyObject>(),
                inFrame: std::ptr::null::<AnyObject>(),
                inContentWorld: &*world,
                withUserGesture: Bool::NO,
                completionHandler: &*done
            ];
            return;
        }
        let _: () = msg_send![
            view,
            evaluateJavaScript: &*nsstring(script),
            inFrame: std::ptr::null::<AnyObject>(),
            inContentWorld: &*world,
            completionHandler: &*done
        ];
    }
}

/// How long the page has between two parts of a step: enough to draw what the
/// first one did, as it has between the moves of a real mouse.
const PARTS: Duration = Duration::from_millis(20);

/// The same for a script that may go on in parts (see `page.js`): `then` hears
/// of the last.
fn run_on(view: Retained<AnyObject>, script: &str, gesture: bool, then: Box<dyn FnOnce(Result<String, String>)>) {
    let same = view.clone();
    run(&view, script, gesture, move |result| match result.as_deref().ok().and_then(crate::pagescript::go_on) {
        Some(next) => {
            let did = result.is_ok_and(|json| crate::pagescript::did(&json));
            let then = move |result: Result<String, String>| then(result.or_else(|e| if did { Ok(crate::pagescript::DONE.into()) } else { Err(e) }));
            after(PARTS, move || run_on(same, &next, gesture, Box::new(then)))
        }
        None => then(result),
    });
}

/// Has `work` done on the main thread, where this is called, after `time`.
fn after(time: Duration, work: impl FnOnce() + 'static) {
    #[repr(C)]
    struct Queue([u8; 0]);
    unsafe extern "C" {
        static _dispatch_main_q: Queue;
        fn dispatch_time(from: u64, by: i64) -> u64;
        fn dispatch_after_f(when: u64, queue: *const Queue, context: *mut c_void, work: extern "C" fn(*mut c_void));
    }
    type Work = Box<dyn FnOnce()>;
    extern "C" fn run(context: *mut c_void) {
        // SAFETY: the box made below, given back once.
        let work = unsafe { Box::from_raw(context.cast::<Work>()) };
        work();
    }
    let work: Box<Work> = Box::new(Box::new(work));
    // SAFETY: libdispatch's own functions; the main queue calls `run` once, on
    // the main thread, with the box.
    unsafe { dispatch_after_f(dispatch_time(0, time.as_nanos() as i64), &raw const _dispatch_main_q, Box::into_raw(work).cast(), run) };
}

/// Runs `f` on what is kept for `view`; `None` for a view let go. No
/// message may be sent from `f`: it could come back here.
fn entry<T>(view: *const AnyObject, f: impl FnOnce(&mut Entry) -> T) -> Option<T> {
    VIEWS.with(|v| v.borrow_mut().get_mut(&(view as usize)).map(f))
}

/// The address of the page in a web view, empty when it has none.
unsafe fn view_url(view: &AnyObject) -> String {
    // SAFETY: the caller passes a WKWebView, on the main thread.
    unsafe {
        let url: *mut AnyObject = msg_send![view, URL];
        url_parts(url).map(|(text, _)| text).unwrap_or_default()
    }
}

/// The content view of the window `view` is in: NyX's own view.
pub(super) unsafe fn content_of(view: &AnyObject) -> Option<Retained<AnyObject>> {
    // SAFETY: the caller passes an NSView, on the main thread.
    unsafe {
        let window: Option<Retained<AnyObject>> = msg_send_id![view, window];
        msg_send_id![&window?, contentView]
    }
}

/// Whether the page has the whole screen, or is on its way there or back:
/// WebKit has its view in a window of its own then, not beside NyX's.
fn has_whole_screen(view: &AnyObject) -> bool {
    // SAFETY: on the main thread; `view` is a live object, asked first whether
    // it is a view.
    unsafe {
        let is_view: bool = msg_send![view, isKindOfClass: class!(NSView)];
        if !is_view {
            return false;
        }
        let its: Option<Retained<AnyObject>> = msg_send_id![view, superview];
        let beside: Option<Retained<AnyObject>> = content_of(view).and_then(|content| msg_send_id![&content, superview]);
        its.is_some_and(|its| beside.is_none_or(|beside| Retained::as_ptr(&its) != Retained::as_ptr(&beside)))
    }
}

/// Whether pages in `view` may ask for the whole screen. One that loaded
/// while they may not has no way to ask until it loads again.
fn may_be_full(view: &AnyObject, may: bool) {
    // SAFETY: on the main thread; a BOOL of WKPreferences, there from macOS
    // 12.3.
    unsafe {
        let config: Retained<AnyObject> = msg_send_id![view, configuration];
        let prefs: Retained<AnyObject> = msg_send_id![&config, preferences];
        let _: () = msg_send![&prefs, setElementFullscreenEnabled: Bool::new(may)];
    }
}

/// Has the page in `view` give the whole screen back, now or once it has it.
fn leave_full(view: *const AnyObject) {
    // SAFETY: a view of ours, alive, on the main thread.
    let Some(view) = (unsafe { view.as_ref() }).filter(|view| has_whole_screen(view)) else {
        return;
    };
    // SAFETY: a WKWebView; an NSInteger, there from macOS 13.
    let state: isize = unsafe { msg_send![view, fullscreenState] };
    match state {
        ENTERS_FULL => {
            entry(view, |e| e.full.ends = true);
        }
        FULL => end_full(view),
        _ => {}
    }
}

/// Ends that at once, whatever the page does. Only for one that is there: on
/// its way WebKit would never come to an end. Its view is then in no window
/// (see `Browser::place`).
fn end_full(view: &AnyObject) {
    let done = RcBlock::new(|| {});
    // SAFETY: a WKWebView, on the main thread; WebKit copies the block, which
    // takes nothing.
    unsafe {
        let _: () = msg_send![view, closeAllMediaPresentationsWithCompletionHandler: &*done];
    }
}

/// What of `view` the delegate hears of. The same each time it is asked.
fn observed(view: &AnyObject) -> impl Iterator<Item = &'static str> {
    // SAFETY: every object answers it.
    let tells: bool = unsafe { msg_send![view, respondsToSelector: sel!(_networkRequestsInProgress)] };
    [FULLSCREEN].into_iter().chain(tells.then_some(REQUESTS))
}

/// The delegate hears no more of that from `view`.
fn stop_observing(view: &AnyObject) {
    if let Some(delegate) = delegate() {
        for key in observed(view) {
            // SAFETY: added in `Browser::make`, and taken off once.
            unsafe {
                let _: () = msg_send![view, removeObserver: &*delegate, forKeyPath: &*nsstring(key)];
            }
        }
    }
}

/// A view goes to the whole screen or comes back, or its page began to load
/// something or has nothing left to.
extern "C" fn view_changed(_this: &AnyObject, _sel: Sel, path: *mut AnyObject, view: *mut AnyObject, _change: *mut AnyObject, _context: *mut c_void) {
    // SAFETY: the object observed, a live WKWebView, on the main thread, and
    // the NSString it was observed by.
    let (Some(view), path) = (unsafe { (view.as_ref(), path.as_ref()) }) else {
        return;
    };
    if path.and_then(ns_text).as_deref() == Some(REQUESTS) {
        // SAFETY: observed only when the view has it; it answers a BOOL.
        let busy: bool = unsafe { msg_send![view, _networkRequestsInProgress] };
        entry(view, |e| e.loads.counts(busy, Instant::now()));
        return;
    }
    // SAFETY: as in `leave_full`.
    let state: isize = unsafe { msg_send![view, fullscreenState] };
    // One that is let go has no entry, and gives it back.
    let known = entry(view, |e| (e.pane, state == FULL && e.full.gives_back(e.hosts.is_some())));
    match (state, known) {
        (FULL, None | Some((_, true))) => end_full(view),
        (NOT_FULL, Some((pane, _))) => push(Event::Returned(pane)),
        (NOT_FULL, None) => {
            let at = |l: &Retained<AnyObject>| Retained::as_ptr(l) == view as *const AnyObject;
            let gone = LEAVING.with(|l| {
                let mut leaving = l.borrow_mut();
                leaving.iter().position(at).map(|i| leaving.remove(i))
            });
            if let Some(gone) = gone {
                stop_observing(&gone);
                // After WebKit is done with it here; the message holds it.
                // SAFETY: on the main thread; it takes and answers nothing.
                unsafe {
                    let _: () = msg_send![
                        &gone,
                        performSelectorOnMainThread: sel!(removeFromSuperview),
                        withObject: std::ptr::null::<AnyObject>(),
                        waitUntilDone: Bool::NO
                    ];
                }
            }
        }
        _ => {}
    }
}

/// The view came to another window or to none. In none it is for WebKit's
/// doing (see `Browser::place`).
extern "C" fn moved_to_window(this: &AnyObject, _sel: Sel) {
    // SAFETY: as in `mouse_down`; `window` is an object or nil.
    let window: Option<Retained<AnyObject>> = unsafe {
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), viewDidMoveToWindow];
        }
        msg_send_id![this, window]
    };
    // Not of a view that is let go.
    if window.is_none()
        && let Some(pane) = entry(this, |e| e.pane)
    {
        push(Event::Returned(pane));
    }
}

/// Puts `view` over `content` where `frame` says, in points from its top left;
/// `at` and `hidden` keep where it is. True when it is to be hidden now, which
/// is left to the caller.
pub(super) unsafe fn place_view(view: &AnyObject, content: &AnyObject, frame: Option<Frame>, at: &Cell<Option<Frame>>, hidden: &Cell<bool>) -> bool {
    // SAFETY: the caller passes two live NSViews, on the main thread.
    unsafe {
        // WebKit leaves it in no window when it ends the whole screen in a
        // hurry.
        let its: Option<Retained<AnyObject>> = msg_send_id![view, superview];
        let ours: Option<Retained<AnyObject>> = msg_send_id![content, superview];
        if let (None, Some(ours)) = (its, ours) {
            at.set(None);
            let _: () = msg_send![&ours, addSubview: view, positioned: ABOVE, relativeTo: content];
        }
        let Some(frame) = frame.filter(|f| f.w >= 1.0 && f.h >= 1.0) else {
            return !hidden.replace(true);
        };
        let flipped: bool = msg_send![content, isFlipped];
        let bounds: Frame = msg_send![content, bounds];
        let local = if flipped { frame } else { Frame { y: bounds.h - frame.y - frame.h, ..frame } };
        let superview: Option<Retained<AnyObject>> = msg_send_id![content, superview];
        if let Some(superview) = superview {
            // The superview counts from the bottom: the same `frame` is
            // elsewhere in it once the window's height changed.
            let to: Frame = msg_send![content, convertRect: local, toView: &*superview];
            if at.replace(Some(to)) != Some(to) {
                let _: () = msg_send![view, setFrame: to];
            }
        }
        if hidden.replace(false) {
            let _: () = msg_send![view, setHidden: Bool::NO];
        }
        false
    }
}

/// Whether `view`, or a view in it, gets its window's keys.
pub(super) fn holds_keys(view: &AnyObject) -> bool {
    // SAFETY: on the main thread; `view` is a live NSView. The first
    // responder may be the window itself, which is no view.
    unsafe {
        let window: Option<Retained<AnyObject>> = msg_send_id![view, window];
        let Some(window) = window else {
            return false;
        };
        let responder: Option<Retained<AnyObject>> = msg_send_id![&window, firstResponder];
        let Some(responder) = responder else {
            return false;
        };
        let is_view: bool = msg_send![&responder, isKindOfClass: class!(NSView)];
        is_view && msg_send![&responder, isDescendantOf: view]
    }
}

/// What an NSError says; for a script that threw, what it threw.
unsafe fn error_text(error: &AnyObject) -> String {
    // SAFETY: the caller passes an NSError; its user info is a dictionary
    // or nil.
    unsafe {
        let info: Option<Retained<AnyObject>> = msg_send_id![error, userInfo];
        let thrown: Option<Retained<AnyObject>> =
            info.and_then(|info| msg_send_id![&info, objectForKey: &*nsstring("WKJavaScriptExceptionMessage")]);
        if let Some(text) = thrown.and_then(|t| ns_text(&t)) {
            return text;
        }
        let text: Option<Retained<AnyObject>> = msg_send_id![error, localizedDescription];
        text.and_then(|t| ns_text(&t)).unwrap_or_default()
    }
}

/// The URL an NSError is about.
unsafe fn error_url(error: &AnyObject) -> Option<String> {
    // SAFETY: the caller passes an NSError; under this key is an NSURL,
    // checked before it is read as one.
    unsafe {
        let info: Option<Retained<AnyObject>> = msg_send_id![error, userInfo];
        let url: Option<Retained<AnyObject>> = msg_send_id![&info?, objectForKey: &*nsstring("NSErrorFailingURLKey")];
        let url = url?;
        let is_url: bool = msg_send![&url, isKindOfClass: class!(NSURL)];
        if !is_url {
            return None;
        }
        url_parts(Retained::as_ptr(&url).cast_mut()).map(|(text, _)| text)
    }
}

/// An NSImage as the bytes of a PNG file.
pub(super) unsafe fn png_data(image: &AnyObject) -> Option<Vec<u8>> {
    // SAFETY: the caller passes an NSImage; each step may answer nil. The
    // bytes are copied while the NSData that has them is held.
    unsafe {
        let tiff: Option<Retained<AnyObject>> = msg_send_id![image, TIFFRepresentation];
        let rep: Option<Retained<AnyObject>> = msg_send_id![class!(NSBitmapImageRep), imageRepWithData: &*tiff?];
        let none: Retained<AnyObject> = msg_send_id![class!(NSDictionary), dictionary];
        let data: Option<Retained<AnyObject>> = msg_send_id![&rep?, representationUsingType: PNG, properties: &*none];
        data_bytes(&*data?)
    }
}

/// The colours of the marks, dark enough for white letters.
const MARKS: [[f64; 3]; COLOURS] =
    [[0.76, 0.09, 0.36], [0.08, 0.36, 0.75], [0.14, 0.45, 0.17], [0.42, 0.11, 0.60], [0.72, 0.25, 0.0], [0.0, 0.39, 0.42]];

/// `marks` drawn on nothing, for a picture of the page of this size: four bytes
/// for each of its dots, red, green, blue and how much covers, which the
/// colours are already less by. On any thread.
pub fn marks_layer(marks: &Marks, width: u32, height: u32) -> Option<Vec<u8>> {
    if marks.width <= 0.0 {
        return None;
    }
    let (w, h) = (width as usize, height as usize);
    // The page counts from the top, in pixels that the picture has more of.
    let scale = f64::from(width) / marks.width;
    let area = |[x, y, w, h]: Area, more: f64| Frame {
        x: x * scale - more,
        y: f64::from(height) - (y + h) * scale - more,
        w: w * scale + 2.0 * more,
        h: h * scale + 2.0 * more,
    };
    // SAFETY: AppKit's messages with the argument types it declares. What is
    // drawn in is this function's own, and the current context a thread's; it
    // is put back. The bytes are read while the NSBitmapImageRep is held.
    autoreleasepool(|_| unsafe {
        let rep: Option<Retained<AnyObject>> = msg_send_id![
            msg_send_id![class!(NSBitmapImageRep), alloc],
            initWithBitmapDataPlanes: std::ptr::null_mut::<*mut u8>(),
            pixelsWide: w as isize,
            pixelsHigh: h as isize,
            bitsPerSample: 8isize,
            samplesPerPixel: 4isize,
            hasAlpha: Bool::YES,
            isPlanar: Bool::NO,
            colorSpaceName: &*nsstring("NSDeviceRGBColorSpace"),
            bytesPerRow: (w * 4) as isize,
            bitsPerPixel: 32isize
        ];
        let rep = rep?;
        let context: Option<Retained<AnyObject>> = msg_send_id![class!(NSGraphicsContext), graphicsContextWithBitmapImageRep: &*rep];
        let context = context?;
        let _: () = msg_send![class!(NSGraphicsContext), saveGraphicsState];
        let _: () = msg_send![class!(NSGraphicsContext), setCurrentContext: &*context];
        let color = |[r, g, b]: [f64; 3]| -> Retained<AnyObject> {
            msg_send_id![class!(NSColor), colorWithSRGBRed: r, green: g, blue: b, alpha: 1.0f64]
        };
        let white = color([1.0; 3]);
        let font: Retained<AnyObject> = msg_send_id![class!(NSFont), monospacedSystemFontOfSize: 11.0 * scale, weight: 0.4f64];
        let words: Retained<AnyObject> = msg_send_id![class!(NSMutableDictionary), dictionary];
        let _: () = msg_send![&words, setObject: &*font, forKey: &*nsstring("NSFont")];
        let _: () = msg_send![&words, setObject: &*white, forKey: &*nsstring("NSColor")];
        for mark in &marks.list {
            let own = color(MARKS[mark.colour % COLOURS]);
            for outline in &mark.outlines {
                // The white one makes it stand out from a page of its colour.
                for (color, width) in [(&white, 2.5), (&own, 1.5)] {
                    let path: Retained<AnyObject> = msg_send_id![class!(NSBezierPath), bezierPathWithRect: area(*outline, scale)];
                    let _: () = msg_send![&path, setLineWidth: width * scale];
                    let _: () = msg_send![&**color, set];
                    let _: () = msg_send![&path, stroke];
                }
            }
        }
        // Over all outlines, so that none crosses a number.
        for mark in &marks.list {
            let own = color(MARKS[mark.colour % COLOURS]);
            for (color, more) in [(&white, scale), (&own, 0.0)] {
                let _: () = msg_send![&**color, set];
                let _: () = msg_send![class!(NSBezierPath), fillRect: area(mark.tag, more)];
            }
            let [x, y, w, h] = mark.tag;
            let _: () = msg_send![&*nsstring(&mark.text), drawInRect: area([x + 3.0, y, w, h], 0.0), withAttributes: &*words];
        }
        let _: () = msg_send![&context, flushGraphics];
        let _: () = msg_send![class!(NSGraphicsContext), restoreGraphicsState];
        let bytes: *const u8 = msg_send![&rep, bitmapData];
        (!bytes.is_null()).then(|| std::slice::from_raw_parts(bytes, w * h * 4).to_vec())
    })
}

/// Runs `work` for pane `pane` on a thread of its own: `Event::Made` with
/// `tag`.
pub fn make(pane: u64, tag: u64, work: Box<Work>) {
    let done = move |made| push(Event::Made { pane, tag, made });
    let run = move || {
        let made = work.run();
        on_main(move || done(made));
    };
    if let Err(e) = std::thread::Builder::new().name("nyx-web-picture".into()).spawn(run) {
        done(Made::Failed(e.to_string()));
    }
}

/// What other threads want done on the main thread, in order.
static FOR_MAIN: Mutex<Vec<Box<dyn FnOnce() + Send>>> = Mutex::new(Vec::new());

/// Has `work` done on the main thread, soon.
fn on_main(work: impl FnOnce() + Send + 'static) {
    fn all() {
        let waiting = std::mem::take(&mut *FOR_MAIN.lock().unwrap_or_else(PoisonError::into_inner));
        for work in waiting {
            work();
        }
    }
    let first = {
        let mut waiting = FOR_MAIN.lock().unwrap_or_else(PoisonError::into_inner);
        waiting.push(Box::new(work));
        waiting.len() == 1
    };
    if first {
        super::chrome::on_main(all);
    }
}

/// How often a page is looked at that somebody waits for: a third of the time
/// a change has to rest, at little cost (see docs/browser.md).
const LOOKS: Duration = Duration::from_millis(120);

/// What its style moves is drawn past the page, and a picture has it as it was
/// when the page was last drawn. An update that changes nothing brings it up to
/// date.
const CURRENT: &str = "try { document.getAnimations().slice(0, 200).forEach((a) => { if (a.playState === 'running') a.effect?.updateTiming({}); }); } catch {} ''";

/// The pixels of a snapshot, as WebKit made them.
struct Pixels {
    width: usize,
    height: usize,
    across: usize,
    bytes: Vec<u8>,
}

impl Pixels {
    fn read(&self, image: &mut Image) -> bool {
        let (w, h) = (self.width, self.height);
        if w == 0 || h == 0 || self.across < w * 4 || self.bytes.len() < self.across * (h - 1) + w * 4 {
            return false;
        }
        (image.width, image.height) = (w as u32, h as u32);
        image.rgb.resize(w * h * 3, 0);
        for (row, to) in self.bytes.chunks(self.across).zip(image.rgb.chunks_exact_mut(w * 3)) {
            for (from, to) in row.as_chunks::<4>().0.iter().zip(to.as_chunks_mut::<3>().0) {
                *to = [from[2], from[1], from[0]];
            }
        }
        true
    }
}

/// Takes one look at the web view at this address for the wait `tag`, which
/// gets nothing at all once it is over.
fn look(view: usize, tag: u64, tx: mpsc::Sender<Option<Pixels>>) {
    if entry(view as *const AnyObject, |e| e.watched) != Some(Some(tag)) {
        return;
    }
    // SAFETY: on the main thread; a web view with an entry is alive.
    unsafe {
        snapshot(&*(view as *const AnyObject), move |image| {
            let _ = tx.send(image.and_then(|image| pixels(image)));
        });
    }
}

/// Takes a picture of what `view` shows: `done` gets an NSImage, or nothing.
unsafe fn snapshot(view: &AnyObject, done: impl Fn(Option<&AnyObject>) + 'static) {
    // SAFETY: WebKit passes an NSImage or nil, alive during the call, on the
    // main thread.
    let done = RcBlock::new(move |image: *mut AnyObject, _error: *mut AnyObject| done(unsafe { image.as_ref() }));
    // SAFETY: the caller passes a web view, on the main thread; a nil
    // configuration takes what is visible, and WebKit copies the block, whose
    // two arguments are objects.
    unsafe {
        let _: () = msg_send![view, takeSnapshotWithConfiguration: std::ptr::null::<AnyObject>(), completionHandler: &*done];
    }
}

/// A CGImage, which only its owner lets go of.
#[repr(transparent)]
struct CgImage(*mut c_void);

// SAFETY: a pointer to CoreGraphics' own struct, as the method declares it.
unsafe impl Encode for CgImage {
    const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGImageGetWidth(image: *mut c_void) -> usize;
    fn CGImageGetHeight(image: *mut c_void) -> usize;
    fn CGImageGetBytesPerRow(image: *mut c_void) -> usize;
    fn CGImageGetBitsPerPixel(image: *mut c_void) -> usize;
    fn CGImageGetBitmapInfo(image: *mut c_void) -> u32;
    fn CGImageGetDataProvider(image: *mut c_void) -> *mut c_void;
    fn CGDataProviderCopyData(provider: *mut c_void) -> *mut AnyObject;
}

/// The pixels of an NSImage as WebKit makes them: blue, green, red and how
/// much covers. `None` for any other.
unsafe fn pixels(image: &AnyObject) -> Option<Pixels> {
    const LITTLE_ENDIAN: u32 = 2 << 12;
    const ALPHA_FIRST: [u32; 3] = [2, 4, 6];
    // SAFETY: the caller passes an NSImage, whose CGImage lives as long as it;
    // the data is this function's to release, and an NSData.
    unsafe {
        let none = std::ptr::null::<AnyObject>();
        let CgImage(cg) = msg_send![image, CGImageForProposedRect: std::ptr::null_mut::<Frame>(), context: none, hints: none];
        if cg.is_null() {
            return None;
        }
        let info = CGImageGetBitmapInfo(cg);
        if CGImageGetBitsPerPixel(cg) != 32 || info & 0x7000 != LITTLE_ENDIAN || !ALPHA_FIRST.contains(&(info & 0x1f)) {
            return None;
        }
        let provider = CGImageGetDataProvider(cg);
        if provider.is_null() {
            return None;
        }
        let data: Retained<AnyObject> = Retained::from_raw(CGDataProviderCopyData(provider))?;
        let bytes = data_bytes(&data)?;
        Some(Pixels { width: CGImageGetWidth(cg), height: CGImageGetHeight(cg), across: CGImageGetBytesPerRow(cg), bytes })
    }
}

/// A key press as the filter asks about it.
pub(super) struct Press {
    pub(super) chars: String,
    pub(super) cmd: bool,
    pub(super) shift: bool,
    pub(super) option: bool,
    pub(super) ctrl: bool,
    /// AppKit's `keyCode`, and whether the key is held down.
    pub(super) code: u16,
    pub(super) repeat: bool,
    /// When it was, in seconds since the Mac started.
    pub(super) at: f64,
}

/// The characters a key press is known by: for a shortcut those NyX finds
/// it by in a terminal too (see `input::shortcut_key_of`), or a layout
/// without Latin letters, and one that is another under ⌘, would have other
/// shortcuts here. `with_all` and `without`: AppKit's `characters` and
/// `charactersIgnoringModifiers`; `code`: its `keyCode`.
fn key_chars(with_all: &str, without: String, code: u16, cmd: bool, option: bool) -> String {
    // Return, Delete, the arrows and the like are no character.
    let named = without.chars().any(|c| c.is_control() || matches!(c, '\u{f700}'..='\u{f8ff}'));
    if !cmd || named {
        return without;
    }
    let physical = PhysicalKey::from_scancode(code.into());
    input::shortcut_key_of(Some(with_all), &Key::Character(without.as_str().into()), physical, option).unwrap_or(without)
}

/// `None` for an event that is no key going down: it has no characters.
pub(super) unsafe fn press(event: *mut AnyObject) -> Option<Press> {
    // SAFETY: the caller passes the NSEvent AppKit gave it; its characters
    // are read only from a key event, as AppKit demands.
    unsafe {
        let event = event.as_ref()?;
        let kind: usize = msg_send![event, type];
        if kind != KEY_DOWN {
            return None;
        }
        let chars: Option<Retained<AnyObject>> = msg_send_id![event, charactersIgnoringModifiers];
        let chars = chars.and_then(|c| ns_text(&c)).unwrap_or_default();
        let with_all: Option<Retained<AnyObject>> = msg_send_id![event, characters];
        let with_all = with_all.and_then(|c| ns_text(&c)).unwrap_or_default();
        let code: u16 = msg_send![event, keyCode];
        let flags: usize = msg_send![event, modifierFlags];
        let (cmd, option) = (flags & COMMAND != 0, flags & OPTION != 0);
        Some(Press {
            chars: key_chars(&with_all, chars, code, cmd, option),
            cmd,
            shift: flags & SHIFT != 0,
            option,
            ctrl: flags & CONTROL != 0,
            code,
            repeat: msg_send![event, isARepeat],
            at: msg_send![event, timestamp],
        })
    }
}

/// Has WebKit give up the address a page was not left for: a change of the
/// page's own address, to the same. It would be loaded at the next launch
/// otherwise (see `Browser::state_bytes`).
const AT_REST: &str = "try { history.replaceState(history.state, ''); } catch {} ''";

/// WebKit's setting, in the app's defaults, for where an inspector opens.
const STARTS_DOCKED: &str = "__WebInspectorPageGroupLevel1__.WebKit2InspectorStartsAttached";

/// Gives a key press to NyX, its page or nobody (see `LastPress::decide`).
/// True when it is the page's: only then may WebKit see it.
unsafe fn is_the_pages(this: &AnyObject, press: &Press, event: *mut AnyObject) -> bool {
    let Some((pane, composing)) = entry(this, |e| (e.pane, e.composing)) else {
        return true;
    };
    // On the whole screen there is no NyX to take any, and Esc is the way back.
    match goes_to(pane, press, leaves_composition(composing, press.cmd) && !has_whole_screen(this)) {
        To::Nyx => {
            // SAFETY: as the caller promises.
            unsafe { hand_over(this, event) };
            false
        }
        To::Nobody => false,
        To::Page { first } => {
            if first && press.chars == "\u{1b}" {
                // It ends the composition; an input method that goes on
                // composing says so again.
                entry(this, |e| e.composing = false);
            }
            if first && !press.repeat {
                entry(this, |e| e.full.by_person = true);
            }
            if first && !press.repeat && PRESSES.contains(&press.code) {
                entry(this, |e| e.forms.touched = true);
                push(Event::Pressed(pane));
            }
            true
        }
    }
}

/// Who gets `press`, which the page of `pane` is offered. `may`: NyX may take
/// it, if it has a use for it.
pub(super) fn goes_to(pane: u64, press: &Press, may: bool) -> To {
    let takes = |takes: KeyFilter| takes(pane, &press.chars, press.cmd, press.shift, press.option, press.ctrl);
    let (last, to) = LAST_PRESS.get().decide(pane, (press.at, press.code), press.repeat, may && KEYS.get().is_some_and(takes));
    LAST_PRESS.set(last);
    to
}

/// The keys go to a page: what is held down went to what had them until now.
pub(super) fn keys_move() {
    LAST_PRESS.set(LAST_PRESS.get().let_go());
}

/// Whether NyX may take a press from a page an input method is `composing`
/// in: its keys are the input method's, Esc too, but for shortcuts.
pub(super) fn leaves_composition(composing: bool, cmd: bool) -> bool {
    cmd || !composing
}

/// Hands a key press to NyX's own view.
pub(super) unsafe fn hand_over(this: &AnyObject, event: *mut AnyObject) {
    // SAFETY: `this` is a live view and `event` the key event AppKit gave
    // it; every NSView answers `keyDown:`.
    unsafe {
        let Some(content) = content_of(this) else {
            return;
        };
        // The key may close this pane: the view must outlive the calls
        // AppKit is still in.
        if let Some(this) = Retained::retain((this as *const AnyObject).cast_mut()) {
            let _ = Retained::autorelease_ptr(this);
        }
        let _: () = msg_send![&content, keyDown: event];
    }
}

fn clicked(view: &AnyObject) {
    let pane = entry(view, |e| {
        e.forms.touched = true;
        e.full.by_person = true;
        e.pane
    });
    if let Some(pane) = pane {
        push(Event::Clicked(pane));
    }
}

extern "C" fn right_mouse_down(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    clicked(this);
    // SAFETY: as in `mouse_down`.
    unsafe {
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), rightMouseDown: event];
        }
    }
}

extern "C" fn mouse_down(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    pressed(this);
    // SAFETY: `event` is the NSEvent AppKit passes; the superclass is
    // WKWebView (named, not `this.class()`'s parent, which may be this
    // class again under a subclass the runtime made).
    unsafe {
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), mouseDown: event];
        }
    }
}

/// AppKit is about to show the menu WebKit made for the page: what of it
/// stays is put back in, with NyX's entries (see `page_menu`).
extern "C" fn will_open_menu(this: &AnyObject, _sel: Sel, menu: *mut AnyObject, event: *mut AnyObject) {
    // SAFETY: AppKit passes an NSMenu and the NSEvent that opens it; the
    // superclass is as in `mouse_down`. The items are held while they are
    // out of the menu.
    unsafe {
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), willOpenMenu: menu, withEvent: event];
        }
        let Some((pane, under)) = entry(this, |e| (e.pane, e.under.take())) else {
            return;
        };
        let (Some(menu), Some(target)) = (menu.as_ref(), delegate()) else {
            return;
        };
        let count: isize = msg_send![menu, numberOfItems];
        let items: Vec<Retained<AnyObject>> = (0..count).map(|i| msg_send_id![menu, itemAtIndex: i]).collect();
        let name = |item: &Retained<AnyObject>| {
            let line: bool = msg_send![item, isSeparatorItem];
            let id: Option<Retained<AnyObject>> = msg_send_id![item, identifier];
            (!line).then(|| id.and_then(|id| ns_text(&id)).unwrap_or_default())
        };
        let names: Vec<Option<String>> = items.iter().map(name).collect();
        // Another menu than a page's, such as a list to choose from.
        if !names.iter().flatten().any(|n| n.starts_with(MENU_PREFIX)) {
            return;
        }
        let rows: Vec<Row> = names.iter().map(|n| n.as_deref().map_or(Row::Line, Row::Item)).collect();
        let slots = page_menu(&rows, under.as_ref().map(Option::as_deref));
        let _: () = msg_send![menu, removeAllItems];
        for slot in slots {
            let item = match slot {
                Slot::Kept(i) => items[i].clone(),
                Slot::AsTab(i) => {
                    let _: () = msg_send![&items[i], setTitle: &*nsstring(MenuItem::OpenLinkInNewTab.title())];
                    items[i].clone()
                }
                Slot::Save(i) => {
                    let _: () = msg_send![&items[i], setTitle: &*nsstring(SAVE_IMAGE)];
                    items[i].clone()
                }
                Slot::Line => msg_send_id![class!(NSMenuItem), separatorItem],
                Slot::Own(own) => {
                    let alloc: Allocated<AnyObject> = msg_send_id![class!(NSMenuItem), alloc];
                    let item: Retained<AnyObject> = msg_send_id![
                        alloc,
                        initWithTitle: &*nsstring(own.title()),
                        action: sel!(nyxPageMenu:),
                        keyEquivalent: &*nsstring("")
                    ];
                    let _: () = msg_send![&item, setTarget: &*target];
                    let _: () = msg_send![&item, setTag: own as isize];
                    item
                }
            };
            let _: () = msg_send![menu, addItem: &*item];
        }
        MENU.with(|m| *m.borrow_mut() = Some((pane, under.flatten())));
    }
}

/// An entry of NyX's was chosen in the menu opened last.
extern "C" fn menu_chosen(_this: &AnyObject, _sel: Sel, item: *mut AnyObject) {
    // SAFETY: AppKit passes the NSMenuItem.
    let tag: isize = unsafe { msg_send![item, tag] };
    let item = usize::try_from(tag).ok().and_then(|tag| MenuItem::ALL.get(tag).copied());
    if let (Some(item), Some((pane, link))) = (item, MENU.with(|m| m.borrow_mut().take())) {
        push(Event::Menu { pane, item, link: link.filter(|_| item == MenuItem::OpenLinkInNewTab) });
    }
}

/// WebKit's own way to say what a menu is opened on: the link is noted for
/// `will_open_menu`, which comes next, and the menu stays as it is.
extern "C" fn menu_for(
    _this: &AnyObject,
    _sel: Sel,
    view: *mut AnyObject,
    menu: *mut AnyObject,
    element: *mut AnyObject,
    _info: *mut AnyObject,
    done: *mut KeyDone,
) {
    // SAFETY: WebKit passes a _WKContextMenuElementInfo and a handler to be
    // called once with an NSMenu. Its classes are its own: each message is
    // asked for first.
    unsafe {
        let get = |from: *const AnyObject, sel: Sel| -> Option<*const AnyObject> {
            let known: bool = !from.is_null() && msg_send![from, respondsToSelector: sel];
            known.then(|| forwarded(from, sel))
        };
        let under = get(element, sel!(hitTestResult)).and_then(|hit| get(hit, sel!(absoluteLinkURL)));
        let under = under.map(|url| url_parts(url.cast_mut()).map(|(text, _)| text));
        entry(view, |e| e.under = under);
        if let Some(done) = done.as_ref() {
            done.call((menu,));
        }
    }
}

/// AppKit offers a shortcut to every view of the window in turn, whichever
/// has the keys: the page answers only for its own. NyX's keys go to NyX,
/// then the page has its turn; WebKit sends the event round again when the
/// page made nothing of it, and only then is it an editing command.
extern "C" fn key_equivalent(this: &AnyObject, _sel: Sel, event: *mut AnyObject) -> Bool {
    if !holds_keys(this) {
        return Bool::NO;
    }
    // SAFETY: `event` is the NSEvent AppKit passes; the superclass is as in
    // `mouse_down`. `sendAction:to:from:` with no target goes along the
    // responder chain, as a menu item's action does.
    unsafe {
        let press = press(event);
        if press.as_ref().is_some_and(|p| !is_the_pages(this, p, event)) {
            return Bool::YES;
        }
        let Some(superclass) = AnyClass::get("WKWebView") else {
            return Bool::NO;
        };
        let used: bool = msg_send![super(this, superclass), performKeyEquivalent: event];
        if used {
            return Bool::YES;
        }
        let Some(action) = press.and_then(|p| edit_action(&p.chars, p.cmd, p.shift, p.option, p.ctrl)) else {
            return Bool::NO;
        };
        let app: Retained<AnyObject> = msg_send_id![class!(NSApplication), sharedApplication];
        let sent: bool = msg_send![&app, sendAction: Sel::register(action), to: std::ptr::null::<AnyObject>(), from: this];
        Bool::new(sent)
    }
}

/// Who has the key that went down last.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Owner {
    /// NyX took it from a page.
    Nyx,
    /// The page of this pane.
    Page(u64),
    /// The keys have moved since: whatever is held down is not the page's.
    Nobody,
}

/// Where a key press goes. `first`: it was not seen before.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum To {
    Nyx,
    Page { first: bool },
    Nobody,
}

/// The last key press a page was offered. It says of the next one whether it
/// is new, a key held down, or one sent round again: WebKit sends a press
/// the page made nothing of through the app once more, as the same event,
/// when the page has answered, and by then something else may have the keys.
/// Time tells those: a press is never older than one a page had before it.
#[derive(Clone, Copy, Debug)]
struct LastPress {
    /// When it went down (see `Press::at`), and its code.
    at: f64,
    code: u16,
    owner: Owner,
    /// The page that got one last, and when the first of those it got in a
    /// row went down: older ones were another page's.
    page: Option<(u64, f64)>,
    /// When the first press any page got went down. One from before that was
    /// no page's: a program that makes presses can give them any time.
    since: f64,
}

impl LastPress {
    const NONE: LastPress = LastPress { at: 0.0, code: 0, owner: Owner::Nobody, page: None, since: f64::INFINITY };

    /// Whether the press of `code` at `at` was here before. Never one
    /// without a time.
    fn again(&self, at: f64, code: u16) -> bool {
        at > 0.0 && at >= self.since && (at < self.at || (at == self.at && code == self.code))
    }

    /// Who gets the press of `code` at `at` that the page of `pane` is
    /// offered, and what is the last one then. `takes`: NyX has a use for
    /// it. That is asked of a new press only; a key held down stays with who
    /// got it: the Return that went to an address would press the page's
    /// button too. One sent round again goes at most to the page that had
    /// it, where WebKit waits for it.
    fn decide(self, pane: u64, (at, code): (f64, u16), repeat: bool, takes: bool) -> (LastPress, To) {
        if self.again(at, code) {
            let had = self.page.is_some_and(|(page, from)| page == pane && at >= from);
            return (self, if had { To::Page { first: false } } else { To::Nobody });
        }
        let held = repeat && (self.owner, self.code) == (Owner::Page(pane), code);
        let mut last = LastPress { at: self.at.max(at), code, ..self };
        if takes && !held {
            last.owner = Owner::Nyx;
            return (last, To::Nyx);
        }
        if repeat && !held {
            return (self, To::Nobody);
        }
        last.owner = Owner::Page(pane);
        if self.page.is_none_or(|(page, _)| page != pane) {
            last.page = Some((pane, last.at));
        }
        if at > 0.0 && self.since == f64::INFINITY {
            last.since = at;
        }
        (last, To::Page { first: true })
    }

    /// The keys went to a page: what is held down now went to what had them
    /// until now.
    fn let_go(self) -> LastPress {
        LastPress { owner: Owner::Nobody, ..self }
    }

    /// Whether NyX's own view takes a press: not one a page had.
    fn is_nyxs(&self, at: f64, code: u16) -> bool {
        !self.again(at, code) || (self.owner == Owner::Nyx && (at, code) == (self.at, self.code))
    }
}

thread_local! {
    static LAST_PRESS: Cell<LastPress> = const { Cell::new(LastPress::NONE) };
}

/// Whether NyX's own view takes the press of `code` at `at` (see
/// `LastPress::is_nyxs`). For winit's `set_key_down_filter`.
pub fn is_new_press(at: f64, code: u16) -> bool {
    LAST_PRESS.get().is_nyxs(at, code)
}

/// The keys leave the page: by NyX's doing, or by AppKit's, which gives them
/// to what is clicked before NyX hears of the click. The caret is noted while
/// it is still there.
extern "C" fn resign_keys(this: &AnyObject, _sel: Sel) -> Bool {
    // Not of a view that is let go.
    if let Some(composing) = entry(this, |e| e.composing) {
        if composing {
            // WebKit ends it anyway, but only after the note, and a place in
            // an editor would then be the one before the word.
            // SAFETY: on the main thread; it takes and answers nothing.
            let _: () = unsafe { msg_send![this, unmarkText] };
        }
        run(this, KEEP_CARET, false, |_| {});
    }
    // SAFETY: as in `mouse_down`; it takes nothing and answers a BOOL.
    unsafe {
        let Some(superclass) = AnyClass::get("WKWebView") else {
            return Bool::YES;
        };
        let gives: bool = msg_send![super(this, superclass), resignFirstResponder];
        Bool::new(gives)
    }
}

/// Keys AppKit does not offer as shortcuts (Escape, plain letters).
extern "C" fn key_down(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    // SAFETY: as in `key_equivalent`.
    unsafe {
        if press(event).is_some_and(|p| !is_the_pages(this, &p, event)) {
            return;
        }
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), keyDown: event];
        }
    }
}

/// An NSRange.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Span {
    pub(super) at: usize,
    pub(super) len: usize,
}

// SAFETY: laid out as NSRange, two NSUIntegers.
unsafe impl Encode for Span {
    const ENCODING: Encoding = Encoding::Struct("_NSRange", &[usize::ENCODING, usize::ENCODING]);
}

// SAFETY: a pointer to one is a pointer to an NSRange.
unsafe impl RefEncode for Span {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Span::ENCODING);
}

/// The person pressed the button in the page: WebKit ends what an input
/// method composes there itself, and tells the view nothing of it.
fn pressed(view: &AnyObject) {
    clicked(view);
    composes(view, false);
}

/// Another page is there: it runs, and nothing is composed in it yet.
fn arrives(entry: &mut Entry) {
    entry.dead = false;
    entry.composing = false;
    entry.stayed = false;
    entry.leaves = false;
    entry.ours = false;
    entry.going = None;
    entry.pages += 1;
    entry.hangs = false;
    entry.freed = None;
    entry.ended = false;
    // WebKit tells no end of what the page before still loaded.
    entry.loads = Loads::default();
}

/// Whether the page's process is to end before a load of the person's: noted,
/// so that its end is not taken for a crash.
fn ends(entry: &mut Entry, now: Instant) -> bool {
    let freed = entry.freed.is_some_and(|at| now.saturating_duration_since(at) < CATCHES_UP);
    let ends = entry.hosts.is_none() && !freed && std::mem::take(&mut entry.hangs);
    entry.ended |= ends;
    ends
}

/// Notes whether an input method composes in the page in `view`. WebKit
/// itself says it only to who waits for the answer.
fn composes(view: &AnyObject, on: bool) {
    entry(view, |e| e.composing = on);
}

/// An input method shows what it composes; nothing ends it.
extern "C" fn set_marked_text(this: &AnyObject, _sel: Sel, text: *mut AnyObject, selected: Span, replaces: Span) {
    // SAFETY: AppKit passes an NSString or an NSAttributedString: both have
    // a length. The superclass is as in `mouse_down`.
    unsafe {
        let length: usize = text.as_ref().map_or(0, |text| msg_send![text, length]);
        composes(this, length > 0);
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), setMarkedText: text, selectedRange: selected, replacementRange: replaces];
        }
    }
}

extern "C" fn unmark_text(this: &AnyObject, _sel: Sel) {
    composes(this, false);
    // SAFETY: as in `mouse_down`.
    unsafe {
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), unmarkText];
        }
    }
}

extern "C" fn insert_text(this: &AnyObject, _sel: Sel, text: *mut AnyObject, replaces: Span) {
    composes(this, false);
    // SAFETY: as in `set_marked_text`.
    unsafe {
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), insertText: text, replacementRange: replaces];
        }
    }
}

/// A modifier went down or up: NyX's view hears of it too, or it would
/// think ⌘ still held after a shortcut it was handed.
extern "C" fn flags_changed(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    // SAFETY: as in `key_equivalent`; every NSView answers `flagsChanged:`.
    unsafe {
        if let Some(content) = content_of(this) {
            let _: () = msg_send![&content, flagsChanged: event];
        }
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), flagsChanged: event];
        }
    }
}

/// WebKit draws pages about 60 times a second, also where the screen shows 120,
/// unless this is off. Where it is not known the page is as it was.
///
/// # Safety
/// On the main thread; `prefs` is a WKPreferences.
unsafe fn as_fast_as_the_screen(prefs: &AnyObject) {
    unsafe {
        let class = class!(WKPreferences);
        let known: bool = msg_send![class, respondsToSelector: sel!(_features)];
        let sets: bool = msg_send![prefs, respondsToSelector: sel!(_setEnabled:forFeature:)];
        if !known || !sets {
            return;
        }
        let features: Retained<AnyObject> = msg_send_id![class, _features];
        let count: usize = msg_send![&features, count];
        for i in 0..count {
            let feature: Retained<AnyObject> = msg_send_id![&features, objectAtIndex: i];
            let key: Option<Retained<AnyObject>> = msg_send_id![&feature, key];
            let is: bool = key.is_some_and(|key| msg_send![&key, isEqualToString: &*nsstring("PreferPageRenderingUpdatesNear60FPSEnabled")]);
            if is {
                let _: () = msg_send![prefs, _setEnabled: Bool::NO, forFeature: &*feature];
            }
        }
    }
}

/// A WKWebView that reports clicks and gives NyX its own keys, made once.
fn view_class() -> Option<&'static AnyClass> {
    if let Some(made) = AnyClass::get("NyXBrowserWebView") {
        return Some(made);
    }
    let mut builder = ClassBuilder::new("NyXBrowserWebView", AnyClass::get("WKWebView")?)?;
    // SAFETY: each function has the signature its selector has in AppKit.
    unsafe {
        builder.add_method(sel!(mouseDown:), mouse_down as extern "C" fn(_, _, _));
        builder.add_method(sel!(rightMouseDown:), right_mouse_down as extern "C" fn(_, _, _));
        builder.add_method(sel!(performKeyEquivalent:), key_equivalent as extern "C" fn(_, _, _) -> _);
        builder.add_method(sel!(keyDown:), key_down as extern "C" fn(_, _, _));
        builder.add_method(sel!(flagsChanged:), flags_changed as extern "C" fn(_, _, _));
        builder.add_method(sel!(resignFirstResponder), resign_keys as extern "C" fn(_, _) -> _);
        builder.add_method(sel!(setMarkedText:selectedRange:replacementRange:), set_marked_text as extern "C" fn(_, _, _, _, _));
        builder.add_method(sel!(unmarkText), unmark_text as extern "C" fn(_, _));
        builder.add_method(sel!(insertText:replacementRange:), insert_text as extern "C" fn(_, _, _, _));
        builder.add_method(sel!(willOpenMenu:withEvent:), will_open_menu as extern "C" fn(_, _, _, _));
        builder.add_method(sel!(viewDidMoveToWindow), moved_to_window as extern "C" fn(_, _));
    }
    Some(builder.register())
}

/// Whether a navigation is the one NyX `asked` for last; `None` when WebKit
/// does not tell which it is.
fn is_asked(navigation: Option<*const AnyObject>, asked: Option<&Retained<AnyObject>>) -> Option<bool> {
    navigation.map(|n| !n.is_null() && asked.is_some_and(|a| Retained::as_ptr(a) == n))
}

extern "C" fn decide_action(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, action: *mut AnyObject, handler: *mut Decision) {
    // SAFETY: WebKit passes a WKNavigationAction and a handler that must
    // be called once. `_isRedirect` is WebKit's own and asked for first.
    unsafe {
        let verdict = (|| {
            let request: Retained<AnyObject> = msg_send_id![action, request];
            let url: *mut AnyObject = msg_send![&request, URL];
            let (url, _) = url_parts(url)?;
            let method: Option<Retained<AnyObject>> = msg_send_id![&request, HTTPMethod];
            let method = method.and_then(|m| ns_text(&m)).unwrap_or_default();
            let kind: isize = msg_send![action, navigationType];
            let source: *mut AnyObject = msg_send![action, sourceFrame];
            // A frame of another site sends its own forms, which no agent
            // can reach.
            let from_page = source.is_null() || msg_send![source, isMainFrame];
            let frame_of = if from_page { String::new() } else { frame_host(source) };
            let flags: usize = msg_send![action, modifierFlags];
            let button: isize = msg_send![action, buttonNumber];
            let tab = in_new_tab(flags, button).filter(|_| kind == LINK_ACTIVATED);
            // `<a download>`.
            let download: bool = msg_send![action, shouldPerformDownload];
            let target: *mut AnyObject = msg_send![action, targetFrame];
            let goes = if target.is_null() {
                Goes::Window
            } else {
                let main: bool = msg_send![target, isMainFrame];
                if main { Goes::Page } else { Goes::Frame }
            };
            let known: bool = msg_send![action, respondsToSelector: sel!(_isRedirect)];
            let redirect: bool = known && msg_send![action, _isRedirect];
            // WebKit's own, asked for first: the very object a load answers.
            let known: bool = msg_send![action, respondsToSelector: sel!(_mainFrameNavigation)];
            let navigation = known.then(|| forwarded(action, sel!(_mainFrameNavigation)));
            let to = host_of(&url);
            // The page may have given itself another address since it came.
            let part = kind != RELOAD && kind != FORM_SUBMITTED && view.as_ref().is_some_and(|v| is_part_of(&url, &view_url(v)));
            let (verdict, event) = entry(view, |e| {
                let pane = e.pane;
                let refused = |why: String| Some(Event::Refused { pane, url: url.clone(), why });
                let home = home(redirect, e.host.as_deref(), e.started.as_ref().map(|s| s.host.as_str()));
                // What leaves the page where it is is still held to where the
                // page may go.
                let aside = |then: Verdict, event: Option<Event>| match decide(&url, Goes::Page, false, home, e.hosts.as_deref()) {
                    Verdict::Block => (Verdict::Block, Some(Event::Blocked { pane, url: url.clone() })),
                    Verdict::Cancel => (Verdict::Cancel, refused(not_opened(&url)).filter(|_| from_page)),
                    _ => (then, event),
                };
                if download && !e.downloads {
                    return (Verdict::Cancel, refused("NyX does not download files".into()).filter(|_| from_page));
                }
                if download {
                    return aside(Verdict::Download, None);
                }
                if let Some(front) = tab.filter(|_| !redirect && to.is_some()) {
                    return aside(Verdict::Cancel, Some(Event::NewTab { pane, url: url.clone(), front, asked: true }));
                }
                let asked = is_asked(navigation, e.asked.as_ref());
                let reloads = goes == Goes::Page && !redirect && asked != Some(false) && std::mem::take(&mut e.forms.reloads);
                // A redirect goes on with what was let through.
                if goes == Goes::Page && !redirect && sends_again(kind, &method) {
                    if e.forms.loads_without(&url, &e.url, reloads) {
                        let ours = asked.unwrap_or(true);
                        // A load of a part of the page says nothing of its own
                        // (see below).
                        e.forms.goes(&url, &e.url, kind, &method, false, ours);
                        return (Verdict::Cancel, Some(Event::Again { pane, url: url.clone(), ours }));
                    }
                    return (Verdict::Cancel, Some(not_again(pane, &url, e.dead)));
                }
                if goes == Goes::Page && redirect && e.hosts.is_some() && e.forms.strays(&url, &e.url, &method) {
                    let why = "a form the page sent by itself was to go on to another site, so it was stopped there";
                    return (Verdict::Cancel, refused(why.into()));
                }
                let inside = e.forms.holds_frame(&frame_of, e.host.as_deref());
                let form = !redirect && is_web(&url) && (from_page || inside || goes != Goes::Frame);
                // Not in place of a load NyX asked for.
                let own = goes == Goes::Page && from_page && kind == FORM_SUBMITTED && e.hosts.is_some() && e.pass.is_none() && e.forms.may_send(&url, &e.url);
                if form && !own && sends_unasked(&url, kind, e.hosts.is_some(), e.form.as_deref()) {
                    let why = "the page tried to send a form the person was not asked about, so it was not sent";
                    return (Verdict::Cancel, refused(why.into()));
                }
                // Until the load NyX asked for shows, it is what goes to
                // its host. Without `_isRedirect` a redirect is taken for
                // the page's own doing, and held to the page's host.
                let ours = !redirect && e.pass.as_ref().is_some_and(|p| p.host == to);
                let verdict = decide(&url, goes, ours, home, e.hosts.as_deref());
                if goes == Goes::Page && !redirect && verdict == Verdict::Allow {
                    e.stayed = false;
                    e.leaves = true;
                    e.ours = is_asked(navigation, e.asked.as_ref()).unwrap_or(ours || matches!(kind, BACK_FORWARD | RELOAD));
                    e.started = to.map(|host| Started { host, url: url.clone() });
                    if goes_on(&url, &e.url, kind) {
                        e.forms.goes(&url, &e.url, kind, &method, own, e.ours);
                        if !part {
                            e.going = Some(Going { navigation: navigation.map_or(0, |n| n as usize), since: Instant::now(), begun: false });
                        }
                    }
                }
                if form && kind == FORM_SUBMITTED && verdict == Verdict::Allow {
                    // Allowed once.
                    e.form = None;
                }
                let event = match verdict {
                    Verdict::Block => Some(Event::Blocked { pane, url: url.clone() }),
                    // The load NyX asked for was sent on to it.
                    Verdict::Cancel if goes == Goes::Page && redirect && e.pass.is_some() => {
                        Some(Event::Failed { pane, url: url.clone(), failure: Failure::Other(not_opened(&url)) })
                    }
                    Verdict::Cancel if goes != Goes::Frame => refused(not_opened(&url)),
                    _ => None,
                };
                (verdict, event)
            })?;
            if let Some(event) = event {
                push(event);
            } else if goes == Goes::Page && verdict == Verdict::Allow {
                // The page is being left from now on, not only once WebKit
                // says that the load began.
                changed(view);
            }
            Some(verdict)
        })();
        let answer = match verdict {
            Some(Verdict::Allow) => ALLOW,
            Some(Verdict::Download) => DOWNLOAD,
            _ => CANCEL,
        };
        if let Some(handler) = handler.as_ref() {
            handler.call((answer,));
        }
    }
}

extern "C" fn decide_response(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, response: *mut AnyObject, handler: *mut Decision) {
    // SAFETY: WebKit passes a WKNavigationResponse and a handler that must
    // be called once. The answer it holds is an NSURLResponse.
    unsafe {
        let shows: bool = msg_send![response, canShowMIMEType];
        let main: bool = msg_send![response, isForMainFrame];
        let answer: Option<Retained<AnyObject>> = msg_send_id![response, response];
        let keeps = entry(view, |e| e.downloads) == Some(true) && (!shows || answer.as_deref().is_some_and(|a| to_keep(a)));
        if keeps && main {
            // It ends here: no page comes of it.
            entry(view, |e| e.started = None);
        } else if main {
            let refreshes = answer.as_deref().is_some_and(|a| says_refresh(a));
            entry(view, |e| e.refreshes = refreshes);
        }
        if !shows && !keeps && main {
            let url: *mut AnyObject = answer.as_ref().map_or(std::ptr::null_mut(), |a| msg_send![a, URL]);
            let url = url_parts(url).map(|(text, _)| text).unwrap_or_default();
            if let Some(pane) = entry(view, |e| e.pane) {
                push(Event::Failed { pane, url, failure: Failure::Other("NyX can\u{2019}t show this kind of file".into()) });
            }
        }
        if let Some(handler) = handler.as_ref() {
            let policy = if keeps { DOWNLOAD } else if shows { ALLOW } else { CANCEL };
            handler.call((policy,));
        }
    }
}

/// Whether a server says that what it answers is to be kept.
unsafe fn to_keep(answer: &AnyObject) -> bool {
    // SAFETY: the caller passes an NSURLResponse.
    unsafe { header(answer, "Content-Disposition") }.is_some_and(|h| is_attachment(&h))
}

/// Whether a server says that its page goes on to another by itself.
unsafe fn says_refresh(answer: &AnyObject) -> bool {
    // SAFETY: the caller passes an NSURLResponse.
    unsafe { header(answer, "Refresh") }.is_some()
}

unsafe fn header(answer: &AnyObject, name: &str) -> Option<String> {
    // SAFETY: the caller passes an NSURLResponse; the header is asked for
    // only of the kind that has any.
    unsafe {
        let http: bool = msg_send![answer, isKindOfClass: class!(NSHTTPURLResponse)];
        if !http {
            return None;
        }
        let header: Option<Retained<AnyObject>> = msg_send_id![answer, valueForHTTPHeaderField: &*nsstring(name)];
        header.and_then(|h| ns_text(&h))
    }
}

/// A navigation, or the answer to one, became a download: it is kept, and
/// asks where to go next (see `download_place`).
extern "C" fn became_download(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, from: *mut AnyObject, download: *mut AnyObject) {
    begins(view, from, download, false);
}

/// WebKit's own news, which its public delegate does not have: the person
/// chose to save an image or what a link leads to, in the page's menu.
extern "C" fn chosen_download(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, download: *mut AnyObject) {
    begins(view, std::ptr::null_mut(), download, true);
}

fn begins(view: *mut AnyObject, from: *mut AnyObject, download: *mut AnyObject, chosen: bool) {
    // SAFETY: WebKit passes a WKDownload, which does not hold its delegate:
    // that one is kept for good. `from` is the WKNavigationAction or the
    // WKNavigationResponse, or nil.
    unsafe {
        let (Some(object), Some(delegate)) = (Retained::retain(download), delegate()) else {
            return;
        };
        let _: () = msg_send![&object, setDelegate: &*delegate];
        if let Some((pane, page)) = entry(view, |e| (e.pane, e.host.clone().unwrap_or_default())) {
            let (from, foreign) = started_by(&object, from, page);
            let (id, began) = (next_id(), Instant::now());
            let download = Download { view: view as usize, pane, object, from, foreign, began, decide: None, to: None };
            DOWNLOADS.with(|d| d.borrow_mut().insert(id, download));
            push(Event::DownloadBegan { pane, id, began, chosen });
        }
    }
}

/// The host that started `download`, and whether it is a frame's of another
/// site than `page`, the host of the page. Before macOS 15.2 the download does
/// not tell its frame, but what it came `from` does.
unsafe fn started_by(download: &AnyObject, from: *const AnyObject, page: String) -> (String, bool) {
    // SAFETY: the caller passes a WKDownload, and a WKNavigationAction, a
    // WKNavigationResponse or nil. Each message is asked for first; each
    // answers a WKFrameInfo or nil.
    unsafe {
        let get = |of: *const AnyObject, sel: Sel| -> Option<*const AnyObject> {
            let known: bool = !of.is_null() && msg_send![of, respondsToSelector: sel];
            known.then(|| forwarded(of, sel)).filter(|frame| !frame.is_null())
        };
        let frame = get(download, sel!(originatingFrame)).or_else(|| get(from, sel!(sourceFrame))).or_else(|| get(from, sel!(_frame)));
        let Some(frame) = frame else {
            return (page, false);
        };
        let main: bool = msg_send![frame, isMainFrame];
        let host = frame_host(frame);
        if main || same_site(&host, &page) {
            return (page, false);
        }
        // One with no host of its own, such as a sandboxed one, is no site's.
        (if host.is_empty() { page } else { host }, true)
    }
}

/// The app says where a download goes, not the page.
extern "C" fn download_place(
    _this: &AnyObject,
    _sel: Sel,
    download: *mut AnyObject,
    response: *mut AnyObject,
    name: *mut AnyObject,
    done: *mut KeyDone,
) {
    // SAFETY: WebKit passes a WKDownload, an NSURLResponse, an NSString and a
    // handler to be called once, which is copied to be kept. The response is
    // sent unchecked messages, in case it is a stand-in as a challenge is.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let asked = download_id(download).and_then(|id| {
            DOWNLOADS.with(|d| {
                let mut downloads = d.borrow_mut();
                let download = downloads.get_mut(&id)?;
                download.decide = Some(done.clone());
                Some((download.pane, id, download.from.clone(), download.foreign, download.began))
            })
        });
        let Some((pane, id, from, foreign, began)) = asked else {
            // The view went before it came to this.
            return done.call((std::ptr::null_mut(),));
        };
        let mut host = String::new();
        if !response.is_null() {
            let url = url_parts(forwarded(response, sel!(URL)).cast_mut()).map(|(text, _)| text).unwrap_or_default();
            host = download_host(&url);
        }
        let name = name.as_ref().and_then(|n| ns_text(n)).unwrap_or_default();
        if host.is_empty() {
            // Made by the page itself (`data:`).
            host = from;
        }
        push(Event::DownloadAsked { pane, id, host, name, foreign, began });
    }
}

extern "C" fn download_finished(_this: &AnyObject, _sel: Sel, download: *mut AnyObject) {
    if let Some((id, download)) = take_download(download)
        && let Some((path, _)) = download.to
    {
        push(Event::DownloadDone { pane: download.pane, id, path });
    }
}

extern "C" fn download_failed(_this: &AnyObject, _sel: Sel, download: *mut AnyObject, error: *mut AnyObject, _resume: *mut AnyObject) {
    // One NyX cancelled is not in the list any more.
    let Some((id, download)) = take_download(download) else {
        return;
    };
    if let Some(decide) = download.decide {
        decide.call((std::ptr::null_mut(),));
    }
    // A piece under the file's own name would be taken for the whole.
    if let Some((path, asked)) = &download.to {
        remove_partial(path, *asked);
    }
    // SAFETY: WebKit passes an NSError.
    let why = unsafe { error.as_ref().map(|e| error_text(e)).unwrap_or_default() };
    push(Event::DownloadFailed { pane: download.pane, id, why });
}

/// The host of the frame that asks.
unsafe fn frame_host(frame: *const AnyObject) -> String {
    // SAFETY: the caller passes a WKFrameInfo or nil; its origin is a
    // WKSecurityOrigin.
    unsafe { if frame.is_null() { String::new() } else { origin_host(forwarded(frame, sel!(securityOrigin))) } }
}

unsafe fn origin_host(origin: *const AnyObject) -> String {
    // SAFETY: the caller passes a WKSecurityOrigin or nil; its host is an
    // NSString.
    unsafe {
        if origin.is_null() {
            return String::new();
        }
        forwarded(origin, sel!(host)).as_ref().and_then(|h| ns_text(h)).map(|h| plain_host(&h)).unwrap_or_default()
    }
}

/// The text of a dialog, as much as is passed on.
unsafe fn message_text(text: *const AnyObject) -> String {
    // SAFETY: the caller passes an NSString or nil.
    let text = unsafe { text.as_ref().and_then(|t| ns_text(t)).unwrap_or_default() };
    text.chars().take(MAX_MESSAGE).collect()
}

extern "C" fn alert(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, text: *mut AnyObject, frame: *mut AnyObject, done: *mut Block<dyn Fn()>) {
    // SAFETY: WebKit passes an NSString, a WKFrameInfo and a handler to be
    // called once, which is copied to be kept.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let (host, message) = (frame_host(frame), message_text(text));
        let event = |pane, id| Event::DialogAsked { pane, id, host, kind: Dialog::Alert, message, default: String::new(), ours: false };
        ask(view, |e| e.dialogs, Handler::Alert(done), event);
    }
}

extern "C" fn confirm(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, text: *mut AnyObject, frame: *mut AnyObject, done: *mut Block<dyn Fn(Bool)>) {
    // SAFETY: as in `alert`.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let (host, message) = (frame_host(frame), message_text(text));
        let event = |pane, id| Event::DialogAsked { pane, id, host, kind: Dialog::Confirm, message, default: String::new(), ours: false };
        ask(view, |e| e.dialogs, Handler::Confirm(done), event);
    }
}

extern "C" fn prompt(
    _this: &AnyObject,
    _sel: Sel,
    view: *mut AnyObject,
    text: *mut AnyObject,
    default: *mut AnyObject,
    frame: *mut AnyObject,
    done: *mut KeyDone,
) {
    // SAFETY: as in `alert`; the default is an NSString or nil.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let (host, message, default) = (frame_host(frame), message_text(text), message_text(default));
        let event = |pane, id| Event::DialogAsked { pane, id, host, kind: Dialog::Prompt, message, default, ours: false };
        ask(view, |e| e.dialogs, Handler::Prompt(done), event);
    }
}

/// WebKit's own question, which its public delegate does not have: the page
/// has something the person typed, and is to be left.
extern "C" fn before_leaving(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, _text: *mut AnyObject, frame: *mut AnyObject, done: *mut Block<dyn Fn(Bool)>) {
    // SAFETY: as in `alert`.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let host = frame_host(frame);
        // The frame WebKit names is the one that has the guard, also when the
        // whole page is to be left.
        let (leaves, ours) = entry(view, |e| (e.leaves, e.leaves && e.ours)).unwrap_or_default();
        let event = |pane, id| Event::DialogAsked { pane, id, host, kind: Dialog::Leave, message: LEAVES.into(), default: String::new(), ours };
        ask(view, |e| e.dialogs, Handler::Leave { done, view: view as usize, frame: !leaves, ours }, event);
    }
}

extern "C" fn open_panel(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, params: *mut AnyObject, frame: *mut AnyObject, done: *mut KeyDone) {
    // SAFETY: as in `alert`; the parameters are a WKOpenPanelParameters, with
    // two BOOLs.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let host = frame_host(frame);
        let is = |sel: Sel| !params.is_null() && unchecked::<Bool>(params, sel).as_bool();
        let (many, folders) = (is(sel!(allowsMultipleSelection)), is(sel!(allowsDirectories)));
        ask(view, |e| e.dialogs, Handler::Files { done, many }, |pane, id| Event::FilesAsked { pane, id, host, many, folders });
    }
}

/// A CGSize.
#[repr(C)]
#[derive(Clone, Copy)]
struct Size {
    w: f64,
    h: f64,
}

// SAFETY: laid out as CGSize, two doubles.
unsafe impl Encode for Size {
    const ENCODING: Encoding = Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING]);
}

/// WebKit's own question, which its public delegate does not have: the page
/// called `print()`, and stands still until the handler is called. A frame
/// taken away right after that call would come out empty otherwise.
extern "C" fn print_wanted(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, frame: *mut AnyObject, _first: Size, done: *mut Block<dyn Fn()>) {
    // SAFETY: as in `alert`; the frame is a _WKFrameHandle.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let frame = Retained::retain(frame);
        ask(view, |e| e.dialogs, Handler::Print { done, frame }, |pane, id| Event::PrintAsked { pane, id });
    }
}

/// The print panel of `Browser::print_asked` is gone. `context`: the number.
extern "C" fn print_ended(_this: &AnyObject, _sel: Sel, _operation: *mut AnyObject, _printed: Bool, context: *mut c_void) {
    print_over(context as usize as u64);
}

/// The devices of a `WKMediaCaptureType`.
fn capture(kind: isize) -> Permission {
    match kind {
        0 => Permission::Camera,
        1 => Permission::Microphone,
        // Of a kind not known, the most is said.
        _ => Permission::CameraAndMicrophone,
    }
}

extern "C" fn media(
    _this: &AnyObject,
    _sel: Sel,
    view: *mut AnyObject,
    origin: *mut AnyObject,
    _frame: *mut AnyObject,
    kind: isize,
    done: *mut Decision,
) {
    // SAFETY: WebKit passes a WKSecurityOrigin and a handler to be called
    // once with a WKPermissionDecision, which is copied to be kept.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let host = origin_host(origin);
        ask(view, |e| e.permissions, Handler::Permit(done), |pane, id| Event::PermissionAsked { pane, id, host, kind: capture(kind) });
    }
}

/// WebKit's own question, which its public delegate does not have.
extern "C" fn location(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, origin: *mut AnyObject, _frame: *mut AnyObject, done: *mut Decision) {
    // SAFETY: as in `media`.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let host = origin_host(origin);
        let event = |pane, id| Event::PermissionAsked { pane, id, host, kind: Permission::Location };
        ask(view, |e| e.permissions, Handler::Permit(done), event);
    }
}

/// As `location`; this handler takes a BOOL.
extern "C" fn notifications(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, origin: *mut AnyObject, done: *mut Block<dyn Fn(Bool)>) {
    // SAFETY: as in `media`.
    unsafe {
        let Some(done) = RcBlock::copy(done) else {
            return;
        };
        let host = origin_host(origin);
        let event = |pane, id| Event::PermissionAsked { pane, id, host, kind: Permission::Notifications };
        ask(view, |e| e.permissions, Handler::Notify(done), event);
    }
}

fn changed(view: *const AnyObject) {
    if let Some(pane) = entry(view, |e| e.pane) {
        push(Event::Changed(pane));
    }
}

/// `didStartProvisionalNavigation:`, and a server's redirect after it.
extern "C" fn did_start(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, navigation: *mut AnyObject) {
    entry(view, |e| {
        // The page before was asked by now.
        e.leaves = false;
        e.going = Some(Going { navigation: navigation as usize, since: Instant::now(), begun: true });
    });
    changed(view);
}

/// Has WebKit tell `delegate`, or nobody any more, of each load of the page in
/// `view`. This is WebKit's own, so it is asked for first: without it only
/// what changes in a page tells that it is at work.
///
/// # Safety
/// `view` is a WKWebView, on the main thread.
unsafe fn hear_loads(view: &AnyObject, delegate: Option<&AnyObject>) {
    // SAFETY: the caller vouches for the view, which keeps the delegate weakly.
    unsafe {
        let known: bool = msg_send![view, respondsToSelector: sel!(_setResourceLoadDelegate:)];
        if known {
            let _: () = msg_send![view, _setResourceLoadDelegate: delegate.map_or(std::ptr::null(), std::ptr::from_ref)];
        }
    }
}

/// A load began: of the page itself or of a frame in it, which is not read and
/// so not waited for.
extern "C" fn load_began(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, load: *mut AnyObject, request: *mut AnyObject) {
    // SAFETY: WebKit passes a `_WKResourceLoadInfo`, whose properties these
    // are, and an NSURLRequest.
    let (id, kind, inside) = unsafe {
        let Some(load) = load.as_ref() else { return };
        let id: u64 = msg_send![load, resourceLoadID];
        let kind: isize = msg_send![load, resourceType];
        let parent: *mut AnyObject = msg_send![load, parentFrame];
        (id, kind, !parent.is_null())
    };
    let Some(what) = fetched(kind).filter(|_| !inside) else { return };
    let now = Instant::now();
    // SAFETY: as above.
    let (method, url) = unsafe {
        let Some(request) = request.as_ref() else { return };
        let accepts: Option<Retained<AnyObject>> = msg_send_id![request, valueForHTTPHeaderField: &*nsstring("Accept")];
        if accepts.and_then(|a| ns_text(&a)).is_some_and(|a| is_stream(&a)) {
            return;
        }
        let method: Option<Retained<AnyObject>> = msg_send_id![request, HTTPMethod];
        let url: *mut AnyObject = msg_send![request, URL];
        (method.and_then(|m| ns_text(&m)).unwrap_or_default(), url_parts(url).map(|(text, _)| text).unwrap_or_default())
    };
    // SAFETY: a live WKWebView; it answers a BOOL.
    let loading: bool = unsafe { msg_send![view, isLoading] };
    entry(view, |e| {
        let name = load_name(&method, &url, &e.url);
        e.loads.began(id, what, &name, loading, now);
    });
}

/// The server began to answer it.
extern "C" fn load_answers(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, load: *mut AnyObject, response: *mut AnyObject) {
    // SAFETY: as in `load_began`, with an NSURLResponse.
    let (id, kind) = unsafe {
        let (Some(load), Some(response)) = (load.as_ref(), response.as_ref()) else { return };
        let id: u64 = msg_send![load, resourceLoadID];
        let kind: Option<Retained<AnyObject>> = msg_send_id![response, MIMEType];
        (id, kind.and_then(|k| ns_text(&k)).unwrap_or_default())
    };
    if is_stream(&kind) {
        entry(view, |e| e.loads.streams(id));
    }
}

/// It ended, well or not.
extern "C" fn load_ended(
    _this: &AnyObject,
    _sel: Sel,
    view: *mut AnyObject,
    load: *mut AnyObject,
    _error: *mut AnyObject,
    _response: *mut AnyObject,
) {
    // SAFETY: as in `load_began`.
    let id: u64 = unsafe {
        let Some(load) = load.as_ref() else { return };
        msg_send![load, resourceLoadID]
    };
    entry(view, |e| e.loads.ended(id, Instant::now()));
}

/// `navigation` failed: the page is not left for it. That of another, such as
/// the page's own that is cut off, says nothing of the one on its way.
fn stops_going(entry: &mut Entry, navigation: *const AnyObject) {
    entry.going.take_if(|g| navigation.is_null() || g.navigation == 0 || g.navigation == navigation as usize);
}

/// Tells whether the page sends itself on to another. WebKit does that only
/// once all of the page is there, and says nothing of it before.
const GOES_ON: &str = "document.querySelector('meta[http-equiv=\"refresh\" i]') ? 'yes' : 'no'";

/// WebKit's own news, which its public delegate does not have: the document
/// is all there. Without it a page counts as ready when it is finished.
extern "C" fn did_ready(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, _navigation: *mut AnyObject) {
    let Some((page, false)) = entry(view, |e| (e.pages, e.refreshes)) else {
        return;
    };
    // SAFETY: `view` is one of ours, alive while WebKit calls its delegate.
    let Some(live) = (unsafe { view.as_ref() }) else {
        return;
    };
    // A page at work may take long to answer.
    let since = Instant::now();
    run(live, GOES_ON, false, move |said| {
        // Another page may be there by now.
        if said.as_deref() == Ok("no")
            && let Some((pane, true)) = entry(view, |e| (e.pane, e.pages == page))
        {
            changed(view);
            push(Event::Ready { pane, since });
        }
    });
}

/// Word from NyX's own script in a page: the tag of a wait that is over.
extern "C" fn script_tells(_this: &AnyObject, _sel: Sel, _controller: *mut AnyObject, message: *mut AnyObject) {
    // SAFETY: WebKit passes a WKScriptMessage, whose body is any object and
    // whose view may be gone.
    let (view, body) = unsafe {
        let Some(message) = message.as_ref() else { return };
        let view: *mut AnyObject = msg_send![message, webView];
        let body: *mut AnyObject = msg_send![message, body];
        (view, body.as_ref().and_then(ns_text))
    };
    if let Some((tag, idle)) = body.and_then(|text| crate::pagescript::parse_told(&text))
        && let Some(pane) = entry(view, |e| e.pane)
    {
        push(Event::Holds { pane, tag, idle });
    }
}

/// The load NyX asked for is over, if `navigation` is that one.
fn end_pass(entry: &mut Entry, navigation: *const AnyObject) -> Option<Pass> {
    let over = |p: &Pass| navigation.is_null() || p.navigation.as_ref().is_some_and(|n| Retained::as_ptr(n) == navigation);
    if entry.pass.as_ref().is_some_and(over) { entry.pass.take() } else { None }
}

extern "C" fn did_commit(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, navigation: *mut AnyObject) {
    // SAFETY: `view` is one of ours, alive while WebKit calls its delegate.
    let url = unsafe { view.as_ref().map(|v| view_url(v)).unwrap_or_default() };
    // The pass is let go only out here: it holds an object.
    let Some((pane, lost, _over)) = entry(view, |e| {
        arrives(e);
        e.forms.arrives(&url);
        e.host = host_of(&url);
        // An address WebKit will not load (a port it keeps from pages) ends
        // as an empty page, and with no error.
        let lost = if is_lost(&url, e.started.as_ref()) { e.started.take().map(|s| s.url) } else { None };
        e.lost = lost.is_some();
        if e.started.as_ref().is_some_and(|s| Some(&s.host) == e.host.as_ref()) {
            e.started = None;
        }
        e.url = url;
        (e.pane, lost, end_pass(e, navigation))
    }) else {
        return;
    };
    // What the page before asked is moot.
    withdraw(view, true);
    changed(view);
    push(Event::Committed(pane));
    if let Some(url) = lost {
        push(Event::Failed { pane, url, failure: Failure::Other("WebKit does not open this address or port".into()) });
    }
}

extern "C" fn did_finish(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, _navigation: *mut AnyObject) {
    changed(view);
    if let Some((pane, false)) = entry(view, |e| (e.pane, std::mem::take(&mut e.lost))) {
        push(Event::Finished(pane));
    }
}

/// `didFailProvisionalNavigation:` (nothing shown yet) and
/// `didFailNavigation:` (part of the page is).
extern "C" fn did_fail(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, navigation: *mut AnyObject, error: *mut AnyObject) {
    entry(view, |e| stops_going(e, navigation));
    let Some((pane, _over)) = entry(view, |e| (e.pane, end_pass(e, navigation))) else {
        return;
    };
    changed(view);
    // SAFETY: WebKit passes a live view of ours and an NSError.
    unsafe {
        let (Some(view), Some(error)) = (view.as_ref(), error.as_ref()) else {
            return;
        };
        let domain: Option<Retained<AnyObject>> = msg_send_id![error, domain];
        let domain = domain.and_then(|d| ns_text(&d)).unwrap_or_default();
        let code: isize = msg_send![error, code];
        if let Some(failure) = failure(&domain, code, &error_text(error)) {
            let url = error_url(error).unwrap_or_else(|| view_url(view));
            push(Event::Failed { pane, url, failure });
        }
    }
}

/// The pass of a load that went with the page's process: WebKit tells of no
/// end of it. Not when NyX `ended` that process, for a load that comes next.
fn lost_pass(entry: &mut Entry, ended: bool) -> Option<Pass> {
    if ended { None } else { entry.pass.take() }
}

extern "C" fn content_died(_this: &AnyObject, _sel: Sel, view: *mut AnyObject) {
    // Loaded again, unless it keeps dying. A page that came from a form is
    // not: `decide_action` stops that, and says why.
    // The pass is let go only out here: it holds an object.
    let Some((pane, ended, revive, _over)) = entry(view, |e| {
        e.dead = true;
        e.loads = Loads::default();
        e.going = None;
        e.hangs = false;
        let ended = std::mem::take(&mut e.ended);
        (e.pane, ended, !ended && may_revive(&mut e.deaths, Instant::now()), lost_pass(e, ended))
    }) else {
        return;
    };
    withdraw(view, true);
    if ended {
        // NyX ended it, and loads something next.
        return;
    }
    // SAFETY: `view` is one of ours, alive while WebKit calls its delegate.
    unsafe {
        if revive {
            let _: Option<Retained<AnyObject>> = msg_send_id![view, reload];
            changed(view);
        } else if let Some(view) = view.as_ref() {
            let url = view_url(view);
            push(Event::Failed { pane, url, failure: Failure::Other("The page keeps crashing".into()) });
        }
    }
}

/// WebKit's own news, which its public delegate does not have: the page has
/// not answered for some seconds.
extern "C" fn hangs(_this: &AnyObject, _sel: Sel, view: *mut AnyObject) {
    entry(view, |e| e.hangs = true);
}

/// It answers again.
extern "C" fn answers(_this: &AnyObject, _sel: Sel, view: *mut AnyObject) {
    entry(view, |e| e.hangs = false);
}

/// A page's new window: no view is made, NyX hears where it leads.
extern "C" fn new_window(
    _this: &AnyObject,
    _sel: Sel,
    view: *mut AnyObject,
    _config: *mut AnyObject,
    action: *mut AnyObject,
    _features: *mut AnyObject,
) -> *mut AnyObject {
    // SAFETY: WebKit passes a WKNavigationAction.
    unsafe {
        let request: Retained<AnyObject> = msg_send_id![action, request];
        let url: *mut AnyObject = msg_send![&request, URL];
        let parts = url_parts(url);
        // One for a script to fill.
        if parts.as_ref().is_none_or(|(url, _)| url.is_empty() || url == "about:blank")
            && let Some(pane) = entry(view, |e| e.pane)
        {
            push(Event::Refused { pane, url: String::new(), why: EMPTY_WINDOW.into() });
        }
        if let Some((url, _)) = parts.filter(|(url, _)| matches!(url_scheme(url).as_str(), "http" | "https" | "blob"))
            && let Some(pane) = entry(view, |e| e.pane)
        {
            let flags: usize = msg_send![action, modifierFlags];
            let button: isize = msg_send![action, buttonNumber];
            let method: Option<Retained<AnyObject>> = msg_send_id![&request, HTTPMethod];
            let method = method.and_then(|m| ns_text(&m)).unwrap_or_default();
            push(window_wanted(pane, url, &method, in_new_tab(flags, button).unwrap_or(true)));
        }
    }
    std::ptr::null_mut()
}

type Answered = Block<dyn Fn(isize, *mut AnyObject)>;
type KeyDone = Block<dyn Fn(*mut AnyObject)>;

/// What is done about a challenge: the system checks a server's certificate
/// itself; anything else (a password, a certificate of the person's) could
/// come from the Keychain, and is declined.
fn disposition(method: &str) -> isize {
    if method == "NSURLAuthenticationMethodServerTrust" { DEFAULT_HANDLING } else { REJECT_SPACE }
}

unsafe extern "C" {
    fn objc_msgSend();
}

/// Sends a message that takes nothing and answers an object, without the
/// check of the receiver's class that `msg_send!` makes in a debug build.
///
/// # Safety
/// `to` is a live object that answers `sel` with an object or nil.
unsafe fn forwarded(to: *const AnyObject, sel: Sel) -> *const AnyObject {
    // SAFETY: the caller vouches for it.
    unsafe { unchecked(to, sel) }
}

/// The same for a message that answers a number, a BOOL or a pointer.
///
/// # Safety
/// `to` is a live object that answers `sel` with an `R`, which is no struct
/// and no floating point number.
unsafe fn unchecked<R>(to: *const AnyObject, sel: Sel) -> R {
    // SAFETY: that is the shape of such a method; the caller vouches for it.
    unsafe {
        let send: unsafe extern "C" fn(*const AnyObject, Sel) -> R = std::mem::transmute(objc_msgSend as unsafe extern "C" fn());
        send(to, sel)
    }
}

unsafe fn answer_challenge(challenge: *mut AnyObject, done: *mut Answered) {
    // SAFETY: the caller passes what WebKit gave it: an
    // NSURLAuthenticationChallenge, and a handler that must be called once.
    unsafe {
        let method = challenge.as_ref().and_then(|challenge| {
            // WebKit's challenge is a stand-in that forwards what it is
            // asked to the real one, so its class has no such method to be
            // checked against: these two are sent unchecked.
            let space = forwarded(challenge, sel!(protectionSpace)).as_ref()?;
            let method = forwarded(space, sel!(authenticationMethod)).as_ref()?;
            ns_text(method)
        });
        if let Some(done) = done.as_ref() {
            done.call((disposition(&method.unwrap_or_default()), std::ptr::null_mut()));
        }
    }
}

extern "C" fn challenged(_this: &AnyObject, _sel: Sel, _view: *mut AnyObject, challenge: *mut AnyObject, done: *mut Answered) {
    // SAFETY: as WebKit passes them.
    unsafe { answer_challenge(challenge, done) }
}

/// The same for what is asked outside a page, as by a service worker.
extern "C" fn store_challenged(_this: &AnyObject, _sel: Sel, challenge: *mut AnyObject, done: *mut Answered) {
    // SAFETY: as WebKit passes them.
    unsafe { answer_challenge(challenge, done) }
}

/// WebKit wraps the keys a page stores with one it keeps in the login
/// Keychain, unless it is given another. None here.
extern "C" fn page_key(_this: &AnyObject, _sel: Sel, _view: *mut AnyObject) -> *mut AnyObject {
    std::ptr::null_mut()
}

extern "C" fn page_key_later(_this: &AnyObject, _sel: Sel, _view: *mut AnyObject, done: *mut KeyDone) {
    // SAFETY: the handler WebKit passes, called once.
    if let Some(done) = unsafe { done.as_ref() } {
        done.call((std::ptr::null_mut(),));
    }
}

/// The store is asked for that key first, and for a worker it is the only
/// one asked: without an answer WebKit goes to the Keychain. So it gets one,
/// made for this run and kept nowhere. What a page wrapped with it cannot
/// be read at the next launch.
extern "C" fn store_key(_this: &AnyObject, _sel: Sel, done: *mut KeyDone) {
    thread_local! {
        static KEY: [u8; 16] = {
            let mut key = [0; 16];
            // SAFETY: writes the 16 bytes it is given; it cannot fail.
            unsafe { libc::arc4random_buf(key.as_mut_ptr().cast(), key.len()) };
            key
        };
    }
    KEY.with(|key| {
        // SAFETY: NSData copies the bytes; the handler WebKit passes is
        // called once.
        unsafe {
            let data: Retained<AnyObject> = msg_send_id![class!(NSData), dataWithBytes: key.as_ptr().cast::<c_void>(), length: key.len()];
            if let Some(done) = done.as_ref() {
                done.call((Retained::as_ptr(&data).cast_mut(),));
            }
        }
    });
}

/// The delegate of the stores.
fn store_delegate_class() -> Option<&'static AnyClass> {
    if let Some(made) = AnyClass::get("NyXBrowserStoreDelegate") {
        return Some(made);
    }
    let mut builder = ClassBuilder::new("NyXBrowserStoreDelegate", class!(NSObject))?;
    // SAFETY: each function has the signature its selector has in WebKit's
    // _WKWebsiteDataStoreDelegate.
    unsafe {
        builder.add_method(sel!(webCryptoMasterKey:), store_key as extern "C" fn(_, _, _));
        builder.add_method(sel!(didReceiveAuthenticationChallenge:completionHandler:), store_challenged as extern "C" fn(_, _, _, _));
    }
    Some(builder.register())
}

type Kept = std::thread::LocalKey<RefCell<Option<Retained<AnyObject>>>>;

/// The one object of `class`, made once and kept in `kept`.
fn only(kept: &'static Kept, class: Option<&'static AnyClass>) -> Option<Retained<AnyObject>> {
    if let Some(d) = kept.with(|d| d.borrow().clone()) {
        return Some(d);
    }
    let class = class?;
    // SAFETY: a plain NSObject subclass.
    let made: Retained<AnyObject> = unsafe { msg_send_id![class, new] };
    kept.with(|d| *d.borrow_mut() = Some(made.clone()));
    Some(made)
}

fn delegate() -> Option<Retained<AnyObject>> {
    only(&DELEGATE, delegate_class())
}

fn store_delegate() -> Option<Retained<AnyObject>> {
    only(&STORE_DELEGATE, store_delegate_class())
}

/// The navigation and UI delegate of every browser view, the delegate of
/// every download and the target of NyX's menu entries.
fn delegate_class() -> Option<&'static AnyClass> {
    // One at a time: two threads that both find none would both make it,
    // and the second would fail. The app asks on the main thread only.
    static MAKING: std::sync::Mutex<()> = std::sync::Mutex::new(());
    let _one = MAKING.lock().unwrap_or_else(|e| e.into_inner());
    if let Some(made) = AnyClass::get("NyXBrowserDelegate") {
        return Some(made);
    }
    let mut builder = ClassBuilder::new("NyXBrowserDelegate", class!(NSObject))?;
    // SAFETY: each function has the signature its selector has in WebKit's
    // WKNavigationDelegate, WKUIDelegate, WKDownloadDelegate and
    // WKScriptMessageHandler; those that start with an underscore are of
    // WebKit's own versions of the first two, and those of a `resourceLoad`
    // of its `_WKResourceLoadDelegate`.
    unsafe {
        builder.add_method(
            sel!(userContentController:didReceiveScriptMessage:),
            script_tells as extern "C" fn(_, _, _, _),
        );
        builder.add_method(
            sel!(webView:decidePolicyForNavigationAction:decisionHandler:),
            decide_action as extern "C" fn(_, _, _, _, _),
        );
        builder.add_method(
            sel!(webView:decidePolicyForNavigationResponse:decisionHandler:),
            decide_response as extern "C" fn(_, _, _, _, _),
        );
        builder.add_method(sel!(webView:didStartProvisionalNavigation:), did_start as extern "C" fn(_, _, _, _));
        builder.add_method(
            sel!(webView:didReceiveServerRedirectForProvisionalNavigation:),
            did_start as extern "C" fn(_, _, _, _),
        );
        builder.add_method(sel!(webView:didCommitNavigation:), did_commit as extern "C" fn(_, _, _, _));
        builder.add_method(sel!(_webView:navigationDidFinishDocumentLoad:), did_ready as extern "C" fn(_, _, _, _));
        builder.add_method(sel!(webView:didFinishNavigation:), did_finish as extern "C" fn(_, _, _, _));
        builder.add_method(
            sel!(webView:didFailProvisionalNavigation:withError:),
            did_fail as extern "C" fn(_, _, _, _, _),
        );
        builder.add_method(sel!(webView:didFailNavigation:withError:), did_fail as extern "C" fn(_, _, _, _, _));
        builder.add_method(sel!(webView:resourceLoad:didSendRequest:), load_began as extern "C" fn(_, _, _, _, _));
        builder.add_method(sel!(webView:resourceLoad:didReceiveResponse:), load_answers as extern "C" fn(_, _, _, _, _));
        builder.add_method(
            sel!(webView:resourceLoad:didCompleteWithError:response:),
            load_ended as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(sel!(webViewWebContentProcessDidTerminate:), content_died as extern "C" fn(_, _, _));
        builder.add_method(sel!(_webViewWebProcessDidBecomeUnresponsive:), hangs as extern "C" fn(_, _, _));
        builder.add_method(sel!(_webViewWebProcessDidBecomeResponsive:), answers as extern "C" fn(_, _, _));
        builder.add_method(
            sel!(webView:didReceiveAuthenticationChallenge:completionHandler:),
            challenged as extern "C" fn(_, _, _, _, _),
        );
        builder.add_method(sel!(_webCryptoMasterKeyForWebView:), page_key as extern "C" fn(_, _, _) -> _);
        builder.add_method(
            sel!(_webCryptoMasterKeyForWebView:completionHandler:),
            page_key_later as extern "C" fn(_, _, _, _),
        );
        builder.add_method(
            sel!(webView:createWebViewWithConfiguration:forNavigationAction:windowFeatures:),
            new_window as extern "C" fn(_, _, _, _, _, _) -> _,
        );
        builder.add_method(
            sel!(webView:runJavaScriptAlertPanelWithMessage:initiatedByFrame:completionHandler:),
            alert as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(
            sel!(webView:runJavaScriptConfirmPanelWithMessage:initiatedByFrame:completionHandler:),
            confirm as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(
            sel!(webView:runJavaScriptTextInputPanelWithPrompt:defaultText:initiatedByFrame:completionHandler:),
            prompt as extern "C" fn(_, _, _, _, _, _, _),
        );
        builder.add_method(
            sel!(_webView:runBeforeUnloadConfirmPanelWithMessage:initiatedByFrame:completionHandler:),
            before_leaving as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(
            sel!(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:),
            open_panel as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(
            sel!(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:),
            media as extern "C" fn(_, _, _, _, _, _, _),
        );
        builder.add_method(
            sel!(_webView:requestGeolocationPermissionForOrigin:initiatedByFrame:decisionHandler:),
            location as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(
            sel!(_webView:requestNotificationPermissionForSecurityOrigin:decisionHandler:),
            notifications as extern "C" fn(_, _, _, _, _),
        );
        builder.add_method(
            sel!(_webView:getContextMenuFromProposedMenu:forElement:userInfo:completionHandler:),
            menu_for as extern "C" fn(_, _, _, _, _, _, _),
        );
        builder.add_method(sel!(nyxPageMenu:), menu_chosen as extern "C" fn(_, _, _));
        builder.add_method(
            sel!(_webView:printFrame:pdfFirstPageSize:completionHandler:),
            print_wanted as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(sel!(nyxPrinted:success:context:), print_ended as extern "C" fn(_, _, _, _, _));
        builder.add_method(
            sel!(observeValueForKeyPath:ofObject:change:context:),
            view_changed as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(sel!(_webView:contextMenuDidCreateDownload:), chosen_download as extern "C" fn(_, _, _, _));
        builder.add_method(sel!(webView:navigationAction:didBecomeDownload:), became_download as extern "C" fn(_, _, _, _, _));
        builder.add_method(sel!(webView:navigationResponse:didBecomeDownload:), became_download as extern "C" fn(_, _, _, _, _));
        builder.add_method(
            sel!(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:),
            download_place as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(sel!(downloadDidFinish:), download_finished as extern "C" fn(_, _, _));
        builder.add_method(sel!(download:didFailWithError:resumeData:), download_failed as extern "C" fn(_, _, _, _, _));
        // Left out, every challenge of a download is declined.
        builder.add_method(
            sel!(download:didReceiveAuthenticationChallenge:completionHandler:),
            challenged as extern "C" fn(_, _, _, _, _),
        );
    }
    Some(builder.register())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hosts(list: &[&str]) -> Vec<String> {
        list.iter().map(|h| h.to_string()).collect()
    }

    /// What a press comes to in `last`, which goes on from it.
    fn offer(last: &mut LastPress, (pane, code): (u64, u16), at: f64, repeat: bool, takes: bool) -> To {
        let (now, to) = last.decide(pane, (at, code), repeat, takes);
        *last = now;
        to
    }

    const NEW: To = To::Page { first: true };
    const AGAIN: To = To::Page { first: false };

    #[test]
    fn a_page_gets_no_key_held_down_since_before_it_had_the_keys() {
        const RETURN: (u64, u16) = (1, 36);
        let mut last = LastPress::NONE;
        // It went to the address: only the repeats come here.
        assert_eq!(offer(&mut last, RETURN, 1.0, true, false), To::Nobody);
        // Pressed again it is the page's, for as long as it is held.
        assert_eq!(offer(&mut last, RETURN, 2.0, false, false), NEW);
        assert_eq!(offer(&mut last, RETURN, 2.5, true, false), NEW);
        assert_eq!(offer(&mut last, (2, 36), 2.6, true, false), To::Nobody, "another page");
        // The page had Return last, then the address had the keys and its
        // Return gave them back.
        last = last.let_go();
        assert_eq!(offer(&mut last, RETURN, 4.0, true, false), To::Nobody);
        // The same when NyX took the key from the page, as an answer.
        assert_eq!(offer(&mut last, RETURN, 5.0, false, false), NEW);
        assert_eq!(offer(&mut last, RETURN, 6.0, false, true), To::Nyx);
        assert_eq!(offer(&mut last, RETURN, 6.5, true, false), To::Nobody);
        assert_eq!(offer(&mut last, (1, 0), 7.0, false, false), NEW);
        assert_eq!(offer(&mut last, RETURN, 7.5, true, false), To::Nobody);
    }

    #[test]
    fn a_key_held_down_stays_with_who_got_it() {
        let mut last = LastPress::NONE;
        // The page had Esc; that something of NyX's opens is no reason to
        // take the rest of it.
        assert_eq!(offer(&mut last, (1, 53), 1.0, false, false), NEW);
        assert_eq!(offer(&mut last, (1, 53), 1.5, true, true), NEW);
        // One NyX has goes on being NyX's, also from before the page had
        // the keys: going through the tabs.
        assert_eq!(offer(&mut last, (1, 30), 2.0, false, true), To::Nyx);
        assert_eq!(offer(&mut last, (1, 30), 2.5, true, true), To::Nyx);
        last = last.let_go();
        assert_eq!(offer(&mut last, (2, 30), 3.0, true, true), To::Nyx);
        assert!(last.is_nyxs(3.0, 30));
    }

    #[test]
    fn a_press_sent_round_again_goes_only_to_the_page_that_had_it() {
        let mut last = LastPress::NONE;
        assert_eq!(offer(&mut last, (1, 36), 5.0, false, false), NEW);
        assert_eq!(offer(&mut last, (1, 36), 5.0, false, false), AGAIN, "no second Return");
        // Not to NyX, though it has a use for it by now, nor to another page.
        assert_eq!(offer(&mut last, (1, 36), 5.0, false, true), AGAIN);
        assert_eq!(offer(&mut last, (2, 36), 5.0, false, false), To::Nobody);
        assert!(!last.is_nyxs(5.0, 36));
        // Another press, another key.
        assert!(last.is_nyxs(5.1, 36) && last.is_nyxs(5.0, 49));
        // NyX taking one in between does not lose the page's: ⌘C, then ⌘=.
        assert_eq!(offer(&mut last, (1, 24), 6.0, false, true), To::Nyx);
        assert_eq!(offer(&mut last, (1, 36), 5.0, false, false), AGAIN);
        // Once another page has the keys, it does not get them.
        assert_eq!(offer(&mut last, (2, 0), 7.0, false, false), NEW);
        assert_eq!(offer(&mut last, (2, 36), 5.0, false, false), To::Nobody);
        assert_eq!(offer(&mut last, (2, 0), 7.0, false, false), AGAIN);
    }

    #[test]
    fn a_page_that_hangs_types_nothing_in_nyx_however_much_it_was_sent() {
        let mut last = LastPress::NONE;
        let times = || (0..1000).map(|n| 5.0 + f64::from(n) * 0.03);
        for at in times() {
            assert_eq!(offer(&mut last, (1, 125), at, at > 5.0, false), NEW);
        }
        assert!(times().all(|at| !last.is_nyxs(at, 125)));
        // Also when the keys went to a page in between.
        assert!(times().all(|at| !last.let_go().is_nyxs(at, 125)));
        assert!(last.is_nyxs(40.0, 125), "pressed since");
    }

    #[test]
    fn nyx_drops_no_press_of_another_program() {
        let mut last = LastPress::NONE;
        assert!(last.is_nyxs(0.0, 36) && last.is_nyxs(5.0, 36), "no page had any");
        assert_eq!(offer(&mut last, (1, 36), 5.0, false, false), NEW);
        // Without a time, or with one from before any page had a key.
        assert!(last.is_nyxs(0.0, 36) && last.is_nyxs(1.0, 36));
        // Without a time every press is a new one, and is held as any other.
        assert_eq!(offer(&mut last, (1, 49), 0.0, false, false), NEW);
        assert_eq!(offer(&mut last, (1, 49), 0.0, false, false), NEW);
        assert_eq!(offer(&mut last, (1, 49), 0.0, true, false), NEW);
        assert_eq!(offer(&mut last, (1, 37), 0.0, false, true), To::Nyx);
        assert!(last.is_nyxs(0.0, 37));
    }

    #[test]
    fn nyx_ignores_a_press_a_page_had_unless_it_is_handed_over() {
        let mut last = LastPress::NONE;
        offer(&mut last, (1, 11), 5.0, false, false);
        LAST_PRESS.set(last);
        assert!(!is_new_press(5.0, 11) && is_new_press(5.5, 11));
        offer(&mut last, (1, 11), 6.0, false, true);
        LAST_PRESS.set(last);
        assert!(is_new_press(6.0, 11), "a shortcut NyX takes from the page");
        assert!(!is_new_press(5.0, 11));
        // That the keys moved does not make the page's last press NyX's.
        offer(&mut last, (1, 11), 7.0, false, false);
        LAST_PRESS.set(last.let_go());
        assert!(!is_new_press(7.0, 11));
        LAST_PRESS.set(LastPress::NONE);
    }

    #[test]
    fn a_press_sent_round_again_does_not_end_the_key_held_since() {
        let (a, b) = ((1, 0), (1, 11));
        let mut last = LastPress::NONE;
        offer(&mut last, a, 1.0, false, false);
        offer(&mut last, b, 1.1, false, false);
        assert_eq!(offer(&mut last, a, 1.0, false, false), AGAIN, "WebKit waits for it");
        assert_eq!(offer(&mut last, b, 1.6, true, false), NEW);
        // Nor does it undo that NyX took a key since.
        assert_eq!(offer(&mut last, (1, 37), 2.0, false, true), To::Nyx);
        assert_eq!(offer(&mut last, b, 1.1, false, false), AGAIN);
        assert_eq!(offer(&mut last, b, 2.5, true, false), To::Nobody);
    }

    #[test]
    fn esc_is_the_input_methods_while_it_composes_in_the_page() {
        assert!(!leaves_composition(true, false), "Esc, Return and letters");
        assert!(leaves_composition(true, true), "a shortcut");
        assert!(leaves_composition(false, false));
        // The Esc that ended it, held down or sent round again, closes
        // nothing of NyX's either; the next one does.
        let mut last = LastPress::NONE;
        assert_eq!(offer(&mut last, (1, 53), 1.0, false, false), NEW);
        assert_eq!(offer(&mut last, (1, 53), 1.0, false, true), AGAIN);
        assert_eq!(offer(&mut last, (1, 53), 1.5, true, true), NEW);
        assert_eq!(offer(&mut last, (1, 53), 2.0, false, true), To::Nyx);
    }

    #[test]
    fn a_view_knows_when_an_input_method_composes_in_it() {
        let view = stand_in();
        composes(&view, true);
        assert_eq!(entry(Retained::as_ptr(&view), |e| e.composing), Some(true));
        composes(&view, false);
        assert_eq!(entry(Retained::as_ptr(&view), |e| e.composing), Some(false));
    }

    #[test]
    fn a_click_or_another_page_ends_what_was_composed() {
        let view = stand_in();
        let composing = || entry(Retained::as_ptr(&view), |e| e.composing);
        composes(&view, true);
        clicked(&view);
        assert_eq!(composing(), Some(true));
        pressed(&view);
        assert_eq!(composing(), Some(false));
        composes(&view, true);
        entry(Retained::as_ptr(&view), arrives);
        assert_eq!(composing(), Some(false));
    }

    /// Asks whether the page in `view` may be left: the question's number, and
    /// what WebKit is told of it.
    fn asks_to_leave(view: &AnyObject) -> (Option<u64>, std::rc::Rc<Cell<Option<bool>>>) {
        let told = std::rc::Rc::new(Cell::new(None));
        let to = told.clone();
        let done: Reply<Bool> = RcBlock::new(move |leaves: Bool| to.set(Some(leaves.as_bool())));
        // SAFETY: the delegate's own method, with its types; a page's words and
        // its frame may be nil.
        unsafe {
            let nil = std::ptr::null::<AnyObject>();
            let _: () = msg_send![
                &delegate().unwrap(),
                _webView: view,
                runBeforeUnloadConfirmPanelWithMessage: nil,
                initiatedByFrame: nil,
                completionHandler: &*done
            ];
        }
        let id = take_events().into_iter().find_map(|e| match e {
            Event::DialogAsked { id, kind: Dialog::Leave, message, .. } if message == LEAVES => Some(id),
            _ => None,
        });
        (id, told)
    }

    #[test]
    fn a_page_that_is_not_left_ends_its_load() {
        let view = stand_in();
        let of = |f: fn(&Entry) -> bool| entry(Retained::as_ptr(&view), |e| f(e)).unwrap();
        let load = || {
            entry(Retained::as_ptr(&view), |e| {
                e.pass = Some(Pass { host: Some("b.test".into()), navigation: None });
                e.started = Some(Started { host: "b.test".into(), url: "https://b.test/".into() });
                (e.leaves, e.ours) = (true, true);
            });
        };
        load();
        let (id, told) = asks_to_leave(&view);
        assert_eq!(told.get(), None, "it waits for the person");
        assert!(dialog_answer(id.unwrap(), Answer::Ok));
        assert_eq!(told.get(), Some(true));
        assert!(of(|e| e.pass.is_some() && e.started.is_some() && !e.stayed), "the load goes on");
        assert!(take_events().is_empty());
        let (id, told) = asks_to_leave(&view);
        assert!(dialog_answer(id.unwrap(), Answer::Cancel));
        assert_eq!(told.get(), Some(false));
        assert!(of(|e| e.pass.is_none() && e.started.is_none() && e.stayed));
        assert_eq!(take_events(), [Event::Changed(7)]);
        // Nobody answers for it: the page holds no one back.
        let (id, told) = asks_to_leave(&view);
        withdraw(Retained::as_ptr(&view), false);
        assert_eq!((told.get(), dialog_answer(id.unwrap(), Answer::Cancel)), (Some(true), false));
        entry(Retained::as_ptr(&view), |e| e.dialogs = false);
        let (id, told) = asks_to_leave(&view);
        assert_eq!((id, told.get()), (None, Some(true)));
    }

    #[test]
    fn a_page_that_hangs_is_ended_only_for_the_person() {
        let view = stand_in();
        let at = Retained::as_ptr(&view);
        let ends = || entry(at, |e| ends(e, Instant::now())).unwrap();
        let hang = || hangs(&view, sel!(_webViewWebProcessDidBecomeUnresponsive:), at.cast_mut());
        assert!(!ends(), "it answers");
        hang();
        answers(&view, sel!(_webViewWebProcessDidBecomeResponsive:), at.cast_mut());
        assert!(!ends(), "it answers again");
        hang();
        entry(at, |e| e.hosts = Some(Vec::new()));
        assert!(!ends(), "an agent drives");
        entry(at, |e| e.hosts = None);
        assert!(ends() && !ends(), "once");
        // Its end is no crash: a load here would raise, as this is no view.
        content_died(&view, sel!(webViewWebContentProcessDidTerminate:), at.cast_mut());
        assert_eq!(entry(at, |e| (e.dead, e.ended, e.deaths.len())), Some((true, false, 0)));
        assert!(take_events().is_empty());
        // Nor is the next page's crash taken for it.
        hang();
        assert!(ends());
        entry(at, arrives);
        assert_eq!(entry(at, |e| (e.hangs, e.ended)), Some((false, false)));
    }

    #[test]
    fn a_page_that_stood_in_a_dialog_does_not_hang() {
        let view = stand_in();
        let at = Retained::as_ptr(&view);
        let now = Instant::now();
        // WebKit's news comes while the dialog is there.
        let answers = |stood: Duration| {
            let (id, told) = asks_to_leave(&view);
            let id = id.unwrap();
            WAITING.with(|w| w.borrow_mut().get_mut(&id).unwrap().asked = now.checked_sub(stood).unwrap());
            hangs(&view, sel!(_webViewWebProcessDidBecomeUnresponsive:), at.cast_mut());
            assert!(dialog_answer(id, Answer::Cancel) && told.get() == Some(false));
        };
        let after = |wait: Duration| entry(at, |e| ends(e, Instant::now() + wait)).unwrap();
        answers(STOOD * 2);
        assert!(!after(Duration::ZERO), "a load just then asks whether to leave");
        assert!(after(CATCHES_UP), "it hangs after all, and WebKit says so only once");
        // A page that asks without end is answered at once, and may be ended.
        entry(at, arrives);
        answers(Duration::ZERO);
        assert!(after(Duration::ZERO));
    }

    #[test]
    fn a_frame_that_is_not_left_ends_no_load_of_the_page() {
        let view = stand_in();
        let at = Retained::as_ptr(&view);
        let of = |f: fn(&Entry) -> bool| entry(at, |e| f(e)).unwrap();
        entry(at, |e| {
            e.pass = Some(Pass { host: Some("b.test".into()), navigation: None });
            e.leaves = true;
        });
        // The page was asked, and is left: its load begins.
        did_start(&view, sel!(webView:didStartProvisionalNavigation:), at.cast_mut(), std::ptr::null_mut());
        assert_eq!(take_events(), [Event::Changed(7)]);
        let (id, told) = asks_to_leave(&view);
        assert!(dialog_answer(id.unwrap(), Answer::Cancel));
        assert_eq!(told.get(), Some(false), "the frame stays");
        assert!(of(|e| e.pass.is_some() && !e.stayed), "and the page goes on");
        take_events();
        // Nor does staying outlive the page.
        entry(at, |e| (e.stayed, e.leaves) = (true, true));
        entry(at, arrives);
        assert!(of(|e| !e.stayed && !e.leaves));
    }

    #[test]
    fn a_page_is_being_left_until_the_load_comes_or_fails() {
        let view = stand_in();
        let at = Retained::as_ptr(&view);
        let (one, other) = (stand_in(), stand_in());
        let goes = || entry(at, |e| e.going.as_ref().is_some_and(|g| g.is_under_way(Instant::now()))).unwrap();
        let start = |n: &Retained<AnyObject>| did_start(&view, sel!(webView:didStartProvisionalNavigation:), at.cast_mut(), Retained::as_ptr(n).cast_mut());
        assert!(!goes());
        start(&one);
        assert!(goes());
        // The end of another load says nothing of it.
        entry(at, |e| stops_going(e, Retained::as_ptr(&other)));
        assert!(goes());
        entry(at, |e| stops_going(e, Retained::as_ptr(&one)));
        assert!(!goes());
        start(&one);
        let pages = entry(at, |e| e.pages).unwrap();
        entry(at, arrives);
        assert!(!goes() && entry(at, |e| e.pages) == Some(pages + 1));
        // Let through, but WebKit never begins it.
        let now = Instant::now();
        let going = Going { navigation: 1, since: now, begun: false };
        assert!(going.is_under_way(now) && !going.is_under_way(now + BEGINS));
        // The person stays.
        start(&one);
        entry(at, |e| stays(e, true));
        assert!(!goes());
        take_events();
    }

    #[test]
    fn a_load_of_nyxs_is_told_from_the_pages_own() {
        let view = stand_in();
        let at = Retained::as_ptr(&view);
        let (nyxs, pages) = (stand_in(), stand_in());
        let is = |n: &Retained<AnyObject>| is_asked(Some(Retained::as_ptr(n)), Some(&nyxs));
        assert_eq!((is(&nyxs), is(&pages)), (Some(true), Some(false)));
        assert_eq!((is_asked(Some(std::ptr::null()), None), is_asked(None, Some(&nyxs))), (Some(false), None));
        // `leaves`, `ours`: what is let through as the page asks.
        let asks = |leaves, ours| {
            entry(at, |e| {
                (e.leaves, e.ours, e.stayed) = (leaves, ours, false);
                e.pass = Some(Pass { host: Some("b.test".into()), navigation: None });
            });
            asks_to_leave(&view).0.unwrap();
            let id = WAITING.with(|w| w.borrow().keys().max().copied()).unwrap();
            WAITING.with(|w| matches!(w.borrow()[&id].handler, Handler::Leave { frame, ours: true, .. } if !frame))
        };
        assert!(asks(true, true) && !asks(true, false));
        assert!(!asks(false, true), "a frame's is not NyX's, whatever was before");
        // The page's own way out ends no load of NyX's that comes next.
        assert!(!asks(true, false));
        assert!(dialog_answer(WAITING.with(|w| w.borrow().keys().max().copied()).unwrap(), Answer::Cancel));
        assert_eq!(entry(at, |e| (e.pass.is_some(), e.stayed)), Some((true, false)));
        take_events();
    }

    #[test]
    fn the_end_of_a_search_leaves_a_caret_where_it_is() {
        let clears = DESELECT.find("removeAllRanges").unwrap();
        assert!(DESELECT[..clears].contains("if (s && !s.isCollapsed)"));
    }

    #[test]
    fn the_host_of_a_url_is_the_one_it_leads_to() {
        let host = |url| host_of(url).unwrap_or_default();
        assert_eq!(host("https://Docs.NyX.test/surface?x=1#a"), "docs.nyx.test");
        assert_eq!(host("https://www.example.com"), "example.com");
        assert_eq!(host("http://localhost:3000/"), "localhost");
        assert_eq!(host("http://[::1]:8080/a"), "::1");
        assert_eq!(host("https://example.com./"), "example.com");
        // The name before `@` is not the host.
        assert_eq!(host("https://docs.nyx.test@evil.test/"), "evil.test");
        assert_eq!(host("https://docs.nyx.test:pw@evil.test:443/@docs.nyx.test"), "evil.test");
        assert_eq!(host("https://evil.test?@docs.nyx.test"), "evil.test");
        assert_eq!(host("https://evil.test\\@docs.nyx.test"), "evil.test");
        for none in ["about:blank", "https://", "https:///x", "", "about:blank#://evil.test/", "blob:https://a.test/1", "ftp://a.test/"] {
            assert_eq!(host_of(none), None, "{none}");
        }
    }

    #[test]
    fn the_guard_holds_a_page_to_the_hosts_allowed() {
        let allowed = hosts(&["www.Allowed.test", "[::1]"]);
        let go = |url, goes, ours| decide(url, goes, ours, Some("docs.test"), Some(&allowed));
        assert_eq!(go("https://docs.test/b", Goes::Page, false), Verdict::Allow);
        assert_eq!(go("https://www.docs.test/b", Goes::Page, false), Verdict::Allow);
        assert_eq!(go("https://allowed.test/", Goes::Page, false), Verdict::Allow);
        assert_eq!(go("http://[::1]:3000/", Goes::Page, false), Verdict::Allow);
        // Another site, also one whose name only looks alike.
        for url in ["https://evil.test/", "https://sub.docs.test/", "https://docs.test.evil.test/", "https://docs.test@evil.test/", "http:///"] {
            assert_eq!(go(url, Goes::Page, false), Verdict::Block, "{url}");
        }
        // What NyX loads, frames and new windows are not held.
        assert_eq!(go("https://evil.test/", Goes::Page, true), Verdict::Allow);
        assert_eq!(go("https://ads.test/", Goes::Frame, false), Verdict::Allow);
        assert_eq!(go("https://evil.test/", Goes::Window, false), Verdict::Allow);
        // No page yet: only the hosts allowed.
        assert_eq!(decide("https://docs.test/", Goes::Page, false, None, Some(&allowed)), Verdict::Block);
    }

    #[test]
    fn a_redirect_is_held_to_where_the_navigation_started() {
        let allowed = hosts(&["allowed.test"]);
        // A page at `page.test`, and a navigation started for `docs.test`.
        let go = |url, guard| decide(url, Goes::Page, false, home(true, Some("page.test"), Some("docs.test")), guard);
        assert_eq!(go("https://www.docs.test/in", Some(&allowed[..])), Verdict::Allow);
        assert_eq!(go("https://allowed.test/", Some(&allowed[..])), Verdict::Allow);
        assert_eq!(go("https://evil.test/", Some(&allowed[..])), Verdict::Block);
        assert_eq!(go("https://page.test/", Some(&allowed[..])), Verdict::Block);
        assert_eq!(go("https://evil.test/", None), Verdict::Allow);
        // Nothing known to have started: only the hosts allowed.
        assert_eq!(decide("https://docs.test/", Goes::Page, false, home(true, Some("docs.test"), None), Some(&allowed)), Verdict::Block);
        // What is no redirect is held to the page's own host.
        assert_eq!(home(false, Some("page.test"), Some("docs.test")), Some("page.test"));
    }

    #[test]
    fn without_a_guard_every_web_address_is_open() {
        for url in ["https://a.test/", "http://b.test/", "about:blank", "about:srcdoc", "blob:https://a.test/1", "data:text/html,x"] {
            assert_eq!(decide(url, Goes::Page, false, None, None), Verdict::Allow, "{url}");
        }
    }

    #[test]
    fn mail_files_and_other_apps_are_never_opened() {
        for url in ["mailto:a@b.test", "file:///etc/passwd", "tel:1", "itms-apps://x", "nyx-file:x", "javascript:1", ""] {
            for goes in [Goes::Page, Goes::Frame, Goes::Window] {
                assert_eq!(decide(url, goes, true, None, None), Verdict::Cancel, "{url}");
            }
        }
    }

    #[test]
    fn errors_are_told_apart() {
        let url = |code| failure("NSURLErrorDomain", code, "why");
        assert_eq!(url(-1003), Some(Failure::HostNotFound));
        assert_eq!(url(-1009), Some(Failure::Offline));
        assert_eq!(url(-1004), Some(Failure::Refused));
        for code in -1204..=-1201 {
            assert_eq!(url(code), Some(Failure::Certificate("why".into())), "{code}");
        }
        assert_eq!(failure("WebKitBlobResource", 1, "why"), Some(Failure::Other("What the page had made is gone".into())));
        // A connection that broke, or a certificate asked of the person.
        for code in [-1200, -1205, -1206] {
            assert_eq!(url(code), Some(Failure::Other("why".into())), "{code}");
        }
        assert_eq!(url(-1001), Some(Failure::Other("why".into())));
        assert_eq!(url(-1199), Some(Failure::Other("why".into())));
        // The same number elsewhere means something else.
        assert_eq!(failure("NSPOSIXErrorDomain", -1003, "why"), Some(Failure::Other("why".into())));
    }

    #[test]
    fn a_form_is_sent_only_where_the_person_allowed_it() {
        let to = "https://docs.test/report";
        assert!(sends_unasked(to, FORM_SUBMITTED, true, None));
        assert!(!sends_unasked(to, FORM_SUBMITTED, true, Some(to)));
        assert!(!sends_unasked("https://docs.test/report?a=1", FORM_SUBMITTED, true, Some("https://docs.test/report?old#x")));
        assert!(sends_unasked("https://docs.test/delete", FORM_SUBMITTED, true, Some(to)));
        // A page that asks for https instead (`upgrade-insecure-requests`),
        // but not the other way round, nor another site or port.
        let plain = "http://docs.test:8080/report";
        assert!(!sends_unasked("https://docs.test:8080/report?a=1", FORM_SUBMITTED, true, Some(plain)));
        assert!(!sends_unasked(to, FORM_SUBMITTED, true, Some("http://docs.test/report")));
        assert!(sends_unasked("http://docs.test/report", FORM_SUBMITTED, true, Some(to)));
        assert!(sends_unasked(to, FORM_SUBMITTED, true, Some(plain)));
        assert!(sends_unasked("https://evil.test/report", FORM_SUBMITTED, true, Some("http://docs.test/report")));
        // The person's own, and what is no form.
        assert!(!sends_unasked(to, FORM_SUBMITTED, false, None));
        for kind in [-1, 0, 2, RELOAD] {
            assert!(!sends_unasked(to, kind, true, None), "{kind}");
        }
    }

    #[test]
    fn a_page_sends_itself_one_form_before_an_agent_does_anything_in_it() {
        let page = "https://docs.test/q/1";
        assert!(Forms::default().may_send(page, page));
        assert!(Forms::default().may_send("https://docs.test/check?a=1", page), "its own site");
        // Clicked or typed in by an agent; the person's click is not that.
        assert!(!Forms { acted: true, ..Forms::default() }.may_send(page, page));
        // A frame of the page's site is held once an agent clicked in one.
        let inside = Forms { inside: true, ..Forms::default() };
        assert!(inside.holds_frame("docs.test", Some("docs.test")) && inside.holds_frame("a.docs.test", Some("docs.test")));
        assert!(!inside.holds_frame("ads.test", Some("docs.test")) && !inside.holds_frame("", Some("docs.test")));
        assert!(!Forms { acted: true, ..Forms::default() }.holds_frame("docs.test", Some("docs.test")));
        assert!(Forms { touched: true, ..Forms::default() }.may_send(page, page));
        // The first only, whether or not a page comes of it.
        let mut forms = Forms::default();
        forms.goes(page, page, FORM_SUBMITTED, "GET", true, false);
        assert!(!forms.may_send(page, page));
        // Nor does what comes of it send another.
        forms.arrives(page);
        assert!(!forms.may_send(page, page), "no loop");
        // What an agent did is forgotten with the page.
        forms.acted = true;
        forms.goes("https://docs.test/q/2", page, LINK_ACTIVATED, "GET", false, false);
        forms.arrives("https://docs.test/q/2");
        assert!(forms.may_send(page, page));
    }

    /// What a page at `page` that `by` was done to comes to by `kind`.
    fn after(mut by: Forms, page: &str, to: &str, kind: isize, method: &str, ours: bool) -> Forms {
        by.goes(to, page, kind, method, false, ours);
        by.arrives(to);
        by
    }

    #[test]
    fn a_page_that_came_of_any_form_sends_none_by_itself() {
        let page = "https://docs.test/q";
        // One the person allowed, or sent themselves.
        for by in [Forms { acted: true, ..Forms::default() }, Forms { touched: true, ..Forms::default() }] {
            assert!(!after(by, page, page, FORM_SUBMITTED, "POST", false).may_send(page, page));
        }
        assert!(!after(Forms { acted: true, ..Forms::default() }, page, page, FORM_SUBMITTED, "GET", false).may_send(page, page));
    }

    #[test]
    fn a_page_that_goes_on_by_itself_gets_no_other_form() {
        let page = "https://docs.test/q";
        let on = |by: Forms, ours: bool| after(by, page, page, LINK_ACTIVATED, "GET", ours).may_send(page, page);
        let answer = || Forms { answer: true, ..Forms::default() };
        assert!(on(Forms::default(), false), "none was sent");
        assert!(!on(answer(), false));
        assert!(!on(Forms { sent: true, ..Forms::default() }, false), "no page came of it");
        let twice = after(answer(), page, page, LINK_ACTIVATED, "GET", false);
        assert!(!on(twice, false));
        // Not when NyX asked for the next, or somebody clicked.
        assert!(on(answer(), true));
        assert!(on(Forms { acted: true, ..answer() }, false));
        assert!(on(Forms { touched: true, ..answer() }, false));
    }

    #[test]
    fn a_page_that_loads_itself_again_at_a_part_of_it_does_not_start_anew() {
        let (page, part) = ("https://docs.test/q", "https://docs.test/q#x");
        // As `decide_action` and `did_commit` do.
        let again = |mut by: Forms, ours: bool| {
            if goes_on(part, page, RELOAD) {
                by.goes(part, page, RELOAD, "GET", false, ours);
            }
            by.arrives(part);
            by
        };
        let strict = || Forms { answer: true, from_form: true, ..Forms::default() };
        let twice = again(again(strict(), false), false);
        assert!(twice.answer && twice.from_form && !twice.may_send(page, part));
        assert!(!again(Forms { sent: true, ..Forms::default() }, false).may_send(page, part));
        assert!(again(Forms::default(), false).may_send(page, part), "none was sent");
        assert!(again(strict(), true).may_send(page, part), "NyX asked for it");
        // What may load nothing leaves a form on its way as it is.
        for kind in [LINK_ACTIVATED, BACK_FORWARD] {
            assert!(!goes_on(part, page, kind) && goes_on("https://docs.test/r", page, kind));
        }
        assert!(goes_on(part, page, FORM_SUBMITTED));
    }

    #[test]
    fn a_load_ends_with_the_process_of_its_page() {
        let view = stand_in();
        let at = Retained::as_ptr(&view);
        entry(at, |e| e.pass = Some(Pass { host: Some("b.test".into()), navigation: None }));
        // NyX ended the process for the load that comes next.
        assert!(entry(at, |e| lost_pass(e, true)).unwrap().is_none());
        assert_eq!(entry(at, |e| e.pass.is_some()), Some(true));
        assert!(entry(at, |e| lost_pass(e, false)).unwrap().is_some());
        assert_eq!(entry(at, |e| e.pass.is_none()), Some(true));
    }

    #[test]
    fn a_page_gone_back_to_sends_no_form_by_itself() {
        let page = "https://docs.test/q";
        for ours in [true, false] {
            let back = after(Forms::default(), "https://docs.test/a", page, BACK_FORWARD, "GET", ours);
            assert!(!back.may_send(page, page));
            // Nor is it known whether somebody had clicked in it.
            assert!(!after(back, page, page, FORM_SUBMITTED, "POST", false).loads_without(page, page, true));
        }
    }

    #[test]
    fn a_form_a_page_sent_itself_is_not_sent_on_to_another_site() {
        let page = "https://docs.test/q";
        let sent = |own: bool| {
            let mut forms = Forms::default();
            forms.goes("https://docs.test/r", page, FORM_SUBMITTED, "POST", own, false);
            forms
        };
        for to in ["http://localhost:3000/api", "https://docs.test:8443/", "http://docs.test/", "https://evil.test/"] {
            assert!(sent(true).strays(to, page, "POST"), "{to}");
            // The page is got, without the form.
            assert!(!sent(true).strays(to, page, "GET"), "{to}");
            // One the person allowed, and no form at all.
            assert!(!sent(false).strays(to, page, "POST"), "{to}");
            assert!(!Forms::default().strays(to, page, "POST"), "{to}");
        }
        assert!(!sent(true).strays("https://www.docs.test/b", page, "POST"));
    }

    #[test]
    fn a_form_sent_on_after_one_of_the_persons_is_not_sent_again() {
        let (shop, pay) = ("https://docs.test/shop", "https://docs.test/pay");
        let itself = |by: Forms| after(by, pay, pay, FORM_SUBMITTED, "POST", false);
        // Buy leads to a page that sends itself a form: the receipt.
        let bought = || after(Forms { touched: true, ..Forms::default() }, shop, pay, FORM_SUBMITTED, "POST", false);
        assert!(!itself(bought()).loads_without(pay, pay, true));
        // Also with a page in between that goes on by itself, or sends one.
        assert!(!itself(after(bought(), pay, pay, LINK_ACTIVATED, "GET", false)).loads_without(pay, pay, true));
        assert!(!itself(itself(bought())).loads_without(pay, pay, true));
        // A check of the browser may take several, and a click starts anew.
        assert!(itself(itself(Forms::default())).loads_without(pay, pay, true));
        let link = after(Forms { touched: true, ..bought() }, pay, pay, LINK_ACTIVATED, "GET", false);
        assert!(itself(link).loads_without(pay, pay, true));
    }

    #[test]
    fn a_form_a_page_sends_itself_stays_on_its_site() {
        let page = "https://www.docs.test/q";
        for to in ["https://docs.test/a", "https://www.docs.test:x/", "https://www.docs.test/"] {
            assert!(same_origin(to, page), "{to}");
        }
        for to in ["https://evil.test/q", "https://a.docs.test/q", "http://www.docs.test/q", "https://docs.test:8443/q", "https://docs.test@evil.test/", "about:blank", ""] {
            assert!(!same_origin(to, page), "{to}");
        }
        assert!(same_origin("https://docs.test/", "http://docs.test/"), "to https it may go");
        assert!(same_origin("http://localhost:3000/a", "http://localhost:3000/b"));
        assert!(!same_origin("http://localhost:3001/a", "http://localhost:3000/b"));
        assert!(!same_origin("", ""));
    }

    #[test]
    fn a_page_that_came_of_its_own_form_loads_again_without_it() {
        let page = "https://docs.test/q/1";
        let sends = |by: Forms, to: &str| after(by, page, to, FORM_SUBMITTED, "POST", false);
        let mut forms = sends(Forms::default(), page);
        assert!(forms.loads_without("https://docs.test/q/1#a", page, false));
        // Not another page of the history, which going back may ask for. But
        // the page itself, when it gave itself another address.
        let paid = "https://docs.test/pay";
        assert!(!forms.loads_without(paid, page, false));
        assert!(forms.loads_without(paid, page, true));
        // Still so when it is gone back to, until a form of the person's
        // leads to that address.
        let next = "https://docs.test/q/2";
        forms = after(forms, page, next, LINK_ACTIVATED, "GET", false);
        assert!(!forms.loads_without(page, next, true), "it is another page");
        forms = after(forms, next, page, BACK_FORWARD, "POST", true);
        assert!(forms.loads_without(page, page, false));
        forms.touched = true;
        assert!(!sends(forms, page).loads_without(page, page, true));
        // One that somebody may have sent, or that went elsewhere.
        assert!(!sends(Forms { touched: true, ..Forms::default() }, page).loads_without(page, page, true));
        assert!(!sends(Forms { acted: true, ..Forms::default() }, page).loads_without(page, page, true));
        assert!(!sends(Forms::default(), paid).loads_without(paid, paid, true));
        assert!(!Forms::default().loads_without(page, page, true));
        // Only so many are kept.
        let mut forms = Forms::default();
        for n in 0..=MOST_UNASKED {
            let page = format!("https://docs.test/{n}");
            forms = after(forms, &page, &page, FORM_SUBMITTED, "POST", false);
        }
        assert_eq!(forms.unasked.len(), MOST_UNASKED);
    }

    #[test]
    fn a_form_for_a_new_window_is_not_sent_without_what_it_holds() {
        let url = || "https://a.test/pay".to_string();
        assert_eq!(window_wanted(3, url(), "GET", true), Event::NewTab { pane: 3, url: url(), front: true, asked: false });
        assert!(matches!(window_wanted(3, url(), "POST", true), Event::Unsent { pane: 3, .. }));
    }

    #[test]
    fn going_to_a_part_of_the_page_is_no_load() {
        let page = "https://a.test/p?x=1#one";
        assert!(is_part_of("https://a.test/p?x=1#two", page) && is_part_of("https://a.test/p?x=1#", page));
        for load in ["https://a.test/p?x=1", "https://a.test/p#two", "https://b.test/p?x=1#two"] {
            assert!(!is_part_of(load, page), "{load}");
        }
        assert!(!is_part_of("https://a.test/#a", ""));
    }

    #[test]
    fn a_form_is_never_sent_again_by_a_reload() {
        assert!(sends_again(FORM_RESUBMITTED, "GET") && sends_again(RELOAD, "POST"));
        // Going back to such a page may show it from the cache.
        assert!(!sends_again(RELOAD, "GET") && !sends_again(2, "POST") && !sends_again(FORM_SUBMITTED, "POST"));
    }

    #[test]
    fn a_page_not_loaded_again_stays_unless_nothing_is_left_of_it() {
        assert!(matches!(not_again(3, "https://a.test/", false), Event::Kept { pane: 3, .. }));
        assert!(matches!(not_again(3, "https://a.test/", true), Event::Failed { pane: 3, url, .. } if url == "https://a.test/"));
    }

    #[test]
    fn a_shortcut_is_the_same_key_on_every_layout() {
        let key = |with_all: &str, without: &str, code| key_chars(with_all, without.into(), code, true, false);
        let option = |with_all: &str, without: &str, code| key_chars(with_all, without.into(), code, true, true);
        // US: ⌘T, ⇧⌘T, ⌥⌘O, ⌥⌘. and those where Option types plain ASCII,
        // ⌥⌘N and ⌥⌘I.
        assert_eq!((key("t", "t", 17), key("t", "T", 17)), ("t".into(), "t".into()));
        assert_eq!((option("ø", "o", 31), option("≥", ".", 47)), ("o".into(), ".".into()));
        assert_eq!((option("~", "n", 45), option("^", "i", 34)), ("n".into(), "i".into()));
        // Russian, whether or not ⌘ gives Latin letters; and a dead key.
        assert_eq!((key("w", "ц", 13), key("ц", "ц", 13), key("", "", 13)), ("w".into(), "w".into(), "w".into()));
        // Dvorak, QWERTY under ⌘: the W key, and the comma.
        assert_eq!((key("w", ",", 13), key(",", "w", 43)), ("w".into(), ",".into()));
        // Return, Delete and the arrows are what they are, as is any key
        // without ⌘.
        for (chars, code) in [("\r", 36), ("\u{7f}", 51), ("\u{f702}", 123)] {
            assert_eq!(key(chars, chars, code), chars);
        }
        assert_eq!(key_chars("ц", "ц".into(), 13, false, false), "ц");
    }

    #[test]
    fn what_is_not_opened_says_so() {
        assert_eq!(not_opened("mailto:a@b.test"), "NyX does not open mailto: links");
        assert_eq!(not_opened("TEL:1"), "NyX does not open tel: links");
        assert_eq!(not_opened("file:///etc/passwd"), "NyX does not open files as web pages");
    }

    #[test]
    fn an_empty_page_in_place_of_an_address_is_a_failure() {
        let started = Started { host: "127.0.0.1".into(), url: "http://127.0.0.1:1/".into() };
        assert!(is_lost("about:blank", Some(&started)) && is_lost("", Some(&started)));
        assert!(!is_lost("http://127.0.0.1:1/", Some(&started)));
        // A page may go to an empty one.
        assert!(!is_lost("about:blank", None));
    }

    #[test]
    fn a_page_does_not_name_a_site_before_it_is_there() {
        let (bank, evil, evil2) = ("https://bank.test/", "https://evil.test/", "https://evil.test/#2");
        let show = |ours, loading, item: Option<&str>| shown_url(bank.into(), ours, loading, item.map(Into::into), evil);
        assert_eq!(show(false, true, Some(evil2)), evil2);
        assert_eq!(show(false, true, None), evil);
        // Going back moves the history before the page.
        assert_eq!(show(false, true, Some(bank)), evil);
        assert_eq!(show(true, true, Some(evil)), bank);
        assert_eq!(show(false, false, Some(evil)), bank);
        assert_eq!(shown_url(bank.into(), false, true, None, ""), bank);
    }

    #[test]
    fn an_address_gets_its_host_in_ascii() {
        assert_eq!(plain_url("https://docs.nyx.test/a?b=c#d").as_deref(), Some("https://docs.nyx.test/a?b=c#d"));
        // A Cyrillic а: another site than apple.com.
        for url in ["https://\u{430}pple.com/x", "https://b\u{fc}cher.test/"] {
            let plain = plain_url(url);
            assert!(plain.as_ref().is_none_or(|u| u.is_ascii() && u.starts_with("https://xn--")), "{plain:?}");
        }
        assert_eq!(plain_url("https://b\u{fc}cher.test/").as_deref(), Some("https://xn--bcher-kva.test/"));
        for bad in ["https://", "https:///x", "http://a.test:port/", "https://a%2etest/", ""] {
            assert_eq!(plain_url(bad), None, "{bad}");
        }
    }

    #[test]
    fn only_a_servers_certificate_is_left_to_the_system() {
        assert_eq!(disposition("NSURLAuthenticationMethodServerTrust"), DEFAULT_HANDLING);
        for method in ["NSURLAuthenticationMethodClientCertificate", "NSURLAuthenticationMethodHTTPBasic", "NSURLAuthenticationMethodNTLM", "NSURLAuthenticationMethodNegotiate", ""] {
            assert_eq!(disposition(method), REJECT_SPACE, "{method}");
        }
    }

    #[test]
    fn keys_of_pages_are_wrapped_without_the_keychain() {
        let ask = |delegate: Retained<AnyObject>, page: bool| {
            let got = std::rc::Rc::new(RefCell::new(Vec::new()));
            let into = got.clone();
            let done = RcBlock::new(move |data: *mut AnyObject| {
                // SAFETY: an NSData or nil, alive during the call.
                let len = unsafe { data.as_ref().map(|d| -> usize { msg_send![d, length] }) };
                into.borrow_mut().push(len);
            });
            // SAFETY: the delegates' own methods, with their types.
            unsafe {
                if page {
                    let nil = std::ptr::null::<AnyObject>();
                    let _: () = msg_send![&delegate, _webCryptoMasterKeyForWebView: nil, completionHandler: &*done];
                } else {
                    let _: () = msg_send![&delegate, webCryptoMasterKey: &*done];
                }
            }
            got.take()
        };
        assert_eq!(ask(delegate().unwrap(), true), [None]);
        assert_eq!(ask(store_delegate().unwrap(), false), [Some(16)]);
    }

    /// An object with an entry, as a view of pane 7 has: enough for what
    /// only looks the view up.
    fn stand_in() -> Retained<AnyObject> {
        // SAFETY: a plain NSObject.
        let view: Retained<AnyObject> = unsafe { msg_send_id![class!(NSObject), new] };
        let entry = Entry {
            pane: 7,
            watched: None,
            host: None,
            url: String::new(),
            started: None,
            going: None,
            pages: 0,
            refreshes: false,
            lost: false,
            form: None,
            hosts: None,
            pass: None,
            deaths: Vec::new(),
            dead: false,
            downloads: true,
            permissions: true,
            dialogs: true,
            rules: false,
            search: 0,
            under: None,
            composing: false,
            stayed: false,
            leaves: false,
            ours: false,
            asked: None,
            hangs: false,
            freed: None,
            ended: false,
            forms: Forms::default(),
            full: Full::default(),
            loads: Loads::default(),
        };
        VIEWS.with(|v| v.borrow_mut().insert(Retained::as_ptr(&view) as usize, entry));
        view
    }

    type Said<T> = std::rc::Rc<RefCell<Vec<T>>>;

    /// Has the delegate ask with a confirm panel; the answers it gets.
    fn confirm_panel(view: &AnyObject) -> Said<bool> {
        let said = Said::default();
        let into = said.clone();
        let done = RcBlock::new(move |yes: Bool| into.borrow_mut().push(yes.as_bool()));
        let nil = std::ptr::null::<AnyObject>();
        // SAFETY: the delegate's own method, with its types.
        unsafe {
            let _: () = msg_send![
                &delegate().unwrap(),
                webView: view,
                runJavaScriptConfirmPanelWithMessage: &*nsstring(&"m".repeat(MAX_MESSAGE + 1)),
                initiatedByFrame: nil,
                completionHandler: &*done
            ];
        }
        said
    }

    #[test]
    fn an_answer_the_page_does_not_read_is_over_after_a_while() {
        let now = Instant::now();
        let ms = |n| now + Duration::from_millis(n);
        let mut loads = Loads::default();
        loads.began(1, Fetched::Data, "POST /save", false, ms(0));
        loads.answered(1, Some(Duration::from_millis(300)), ms(100));
        loads.answered(1, None, ms(200)); // More of it.
        assert_eq!(loads.next(), Some(ms(500)));
        assert_eq!(loads.now(ms(499)).loads[0].ended, None);
        assert_eq!(loads.now(ms(500)).loads[0].ended, Some(ms(200)));
        assert_eq!(loads.next(), None);
        // One that ends by itself is no longer waited for.
        loads.began(2, Fetched::Data, "GET /a", false, ms(600));
        loads.answered(2, Some(Duration::from_millis(300)), ms(610));
        loads.ended(2, ms(620));
        assert_eq!(loads.next(), None);
    }

    #[test]
    fn a_load_is_known_from_its_start_to_a_while_after_its_end() {
        let view = stand_in();
        let at = Retained::as_ptr(&view);
        let now = Instant::now();
        let ms = |n| now + Duration::from_millis(n);
        let mut loads = Loads::default();
        assert_eq!(loads.now(now), Fetching::default());
        let known = |loads: &mut Loads, at| loads.now(at).loads.iter().map(|l| (l.id, l.ended)).collect::<Vec<_>>();
        loads.began(1, Fetched::Data, "GET /a", false, ms(0));
        loads.began(2, Fetched::Data, "GET /b", false, ms(50));
        loads.began(3, Fetched::Picture, "GET /c", false, ms(70));
        // Sent on to another address, it is the same load.
        loads.began(1, Fetched::Data, "GET /d", false, ms(75));
        loads.ended(2, ms(80));
        loads.ended(9, ms(95));
        assert_eq!(known(&mut loads, ms(95)), [(1, None), (2, Some(ms(80))), (3, None)]);
        assert_eq!((loads.all[0].began, &*loads.all[0].name), (ms(0), "GET /a"));
        // A stream has no end to wait for.
        loads.began(4, Fetched::Data, "GET /news", false, ms(100));
        loads.streams(4);
        assert_eq!(known(&mut loads, ms(100)).len(), 3);
        // They are forgotten in the end, and those that never end do not
        // pile up.
        loads.ended(3, ms(100 + REMEMBERED.as_millis() as u64));
        assert_eq!(known(&mut loads, now).len(), 2);
        for id in 0..5_000 {
            loads.began(100 + id, Fetched::Data, "GET /", true, ms(id));
        }
        assert_eq!((loads.all.len(), loads.counted.len()), (MOST_LOADS, MOST_LOADS));
        // Another page, or none, has none of them.
        let begins = || entry(at, |e| e.loads.began(1, Fetched::Data, "GET /", false, now));
        let none = || entry(at, |e| e.loads.now(now)) == Some(Fetching::default());
        begins();
        assert!(!none());
        entry(at, arrives);
        assert!(none());
        begins();
        // Ended by NyX, as a load here would raise.
        entry(at, |e| e.ended = true);
        content_died(&view, sel!(webViewWebContentProcessDidTerminate:), at.cast_mut());
        assert!(none());
    }

    #[test]
    fn what_a_script_gave_up_ends_when_webkit_counts_nothing_more() {
        let now = Instant::now();
        let ms = |n| now + Duration::from_millis(n);
        let open = |loads: &mut Loads, at| loads.now(at).loads.iter().filter(|l| l.ended.is_none()).map(|l| l.id).collect::<Vec<_>>();
        let mut loads = Loads::default();
        // One it does not count, as a page's own; one while the page loads;
        // one told of before and one after the count began.
        loads.began(1, Fetched::Data, "GET /", false, ms(0));
        loads.began(2, Fetched::Data, "GET /", true, ms(10));
        loads.began(3, Fetched::Data, "GET /", false, ms(480));
        loads.counts(true, ms(500));
        loads.began(4, Fetched::Data, "GET /", false, ms(520));
        loads.counts(false, ms(600));
        assert_eq!(open(&mut loads, ms(699)), [1, 2, 3, 4]);
        assert_eq!(open(&mut loads, ms(700)), [1]);
        assert_eq!(loads.all[1].ended, Some(ms(600)));
        // The next one began as the one before it ended.
        loads.counts(true, ms(800));
        loads.began(5, Fetched::Data, "GET /", false, ms(810));
        loads.counts(false, ms(820));
        loads.counts(true, ms(821));
        assert_eq!(open(&mut loads, ms(5000)), [1, 5]);
        loads.counts(false, ms(5000));
        assert_eq!(open(&mut loads, ms(5100)), [1]);
    }

    #[test]
    fn streams_and_reports_are_not_waited_for() {
        assert_eq!([-1, 0, 1, 2, 3, 7, 8, 9, 13].map(fetched), [None; 9]);
        assert_eq!([4, 6].map(fetched), [Some(Fetched::Picture); 2]);
        assert_eq!([5, 10, 11, 12].map(fetched), [Some(Fetched::Data); 4]);
        assert!(is_stream("Text/Event-Stream; charset=utf-8") && !is_stream("text/html") && !is_stream(""));
    }

    #[test]
    fn a_load_is_named_without_what_it_says_to_the_server() {
        let page = "https://docs.test/surface?x=1";
        assert_eq!(load_name("GET", "https://docs.test/api/search?q=secret", page), "GET /api/search…");
        assert_eq!(load_name("POST", "https://api.test/graphql/", page), "POST api.test/graphql/");
        assert_eq!(load_name("GET", "https://docs.test", page), "GET /");
        let long = load_name("GET", &format!("https://docs.test/{}", "é".repeat(200)), page);
        assert_eq!((long.chars().count(), long.ends_with("é…")), (4 + MOST_NAMED + 1, true));
    }

    #[test]
    fn a_question_is_answered_once() {
        let view = stand_in();
        let said = confirm_panel(&view);
        let events = take_events();
        let [Event::DialogAsked { pane: 7, id, kind: Dialog::Confirm, message, .. }] = &events[..] else {
            panic!("{events:?}");
        };
        assert_eq!(message.len(), MAX_MESSAGE);
        assert!(said.borrow().is_empty());
        // Not by an answer to something else.
        assert!(!permission_answer(*id, true) && !files_answer(*id, None) && !dialog_answer(id + 1, Answer::Ok));
        assert!(dialog_answer(*id, Answer::Ok) && !dialog_answer(*id, Answer::Cancel));
        withdraw(Retained::as_ptr(&view), true);
        assert_eq!(*said.borrow(), [true]);
        assert_eq!(take_events(), []);
    }

    #[test]
    fn a_page_that_leaves_is_told_no() {
        let (view, other) = (stand_in(), stand_in());
        let (said, others) = (confirm_panel(&view), confirm_panel(&other));
        assert_eq!(take_events().len(), 2);
        withdraw(Retained::as_ptr(&view), true);
        assert_eq!((said.take(), others.take()), (vec![false], vec![]));
        assert!(matches!(take_events()[..], [Event::Withdrawn { pane: 7, .. }]));
        withdraw(Retained::as_ptr(&other), false);
        assert_eq!((others.take(), take_events()), (vec![false], vec![]));
    }

    #[test]
    fn what_the_app_does_not_answer_for_is_refused_at_once() {
        let view = stand_in();
        entry(Retained::as_ptr(&view), |e| (e.dialogs, e.permissions) = (false, false));
        assert_eq!(confirm_panel(&view).take(), [false]);
        let said: Said<isize> = Said::default();
        let into = said.clone();
        let done = RcBlock::new(move |answer: isize| into.borrow_mut().push(answer));
        let ask = |view: &AnyObject| {
            let nil = std::ptr::null::<AnyObject>();
            // SAFETY: the delegate's own method, with its types.
            unsafe {
                let _: () = msg_send![
                    &delegate().unwrap(),
                    _webView: view,
                    requestGeolocationPermissionForOrigin: nil,
                    initiatedByFrame: nil,
                    decisionHandler: &*done
                ];
            }
        };
        ask(&view);
        assert_eq!((said.take(), take_events()), (vec![DENY], vec![]));
        entry(Retained::as_ptr(&view), |e| e.permissions = true);
        ask(&view);
        let events = take_events();
        let [Event::PermissionAsked { id, kind: Permission::Location, .. }] = events[..] else {
            panic!("{events:?}");
        };
        assert!(permission_answer(id, true));
        assert_eq!(said.take(), [GRANT]);
        // A view that is gone.
        VIEWS.with(|v| v.borrow_mut().clear());
        ask(&view);
        assert_eq!((said.take(), take_events()), (vec![DENY], vec![]));
    }

    #[test]
    fn a_download_goes_only_where_nothing_is() {
        let view = stand_in();
        let said: Said<Option<String>> = Said::default();
        let start = |id: u64| {
            let into = said.clone();
            let decide = RcBlock::new(move |url: *mut AnyObject| {
                // SAFETY: an NSURL or nil.
                into.borrow_mut().push(unsafe { url_parts(url) }.map(|(text, _)| text));
            });
            // SAFETY: a plain NSObject in place of the WKDownload, which is
            // sent nothing before it has a place.
            let object: Retained<AnyObject> = unsafe { msg_send_id![class!(NSObject), new] };
            let download = Download { view: Retained::as_ptr(&view) as usize, pane: 7, object, from: String::new(), foreign: false, began: Instant::now(), decide: Some(decide), to: None };
            DOWNLOADS.with(|d| d.borrow_mut().insert(id, download));
        };
        let dir = std::env::temp_dir().join(format!("nyx-download-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let taken = dir.join("taken");
        std::fs::write(&taken, "theirs").unwrap();
        start(1);
        assert!(!download_to(1, &taken) && !download_to(2, &dir.join("x")));
        assert!(said.borrow().is_empty());
        let free = dir.join("free");
        assert!(download_to(1, &free) && !download_to(1, &free));
        assert!(said.take()[0].as_ref().is_some_and(|url| url.starts_with("file:///") && url.ends_with("/free")));
        // One not told where: cancelled, or its view gone.
        start(3);
        assert!(download_cancel(3) && !download_cancel(3));
        start(4);
        drop_unanswered(Retained::as_ptr(&view));
        assert_eq!(said.take(), [None, None]);
        assert!(DOWNLOADS.with(|d| d.borrow().keys().eq([&1])));
        // Only a piece the download made itself is removed.
        let (before, after) = (SystemTime::UNIX_EPOCH, SystemTime::now() + std::time::Duration::from_secs(60));
        remove_partial(&taken, after);
        assert!(taken.exists());
        remove_partial(&taken, before);
        assert!(!taken.exists());
        std::fs::remove_dir(&dir).unwrap();
    }

    #[test]
    fn a_click_opens_a_tab_with_command_or_the_middle_button() {
        assert_eq!(in_new_tab(0, 1), None);
        assert_eq!(in_new_tab(SHIFT | OPTION | CONTROL, 1), None);
        assert_eq!(in_new_tab(COMMAND, 1), Some(false));
        assert_eq!(in_new_tab(COMMAND | SHIFT, 1), Some(true));
        assert_eq!((in_new_tab(0, MIDDLE), in_new_tab(SHIFT, MIDDLE)), (Some(false), Some(true)));
        // The right one.
        assert_eq!(in_new_tab(0, 2), None);
    }

    #[test]
    fn a_file_to_keep_says_so() {
        assert!(is_attachment("attachment") && is_attachment(" Attachment ; filename=\"a;b\""));
        assert!(!is_attachment("inline; filename=attachment") && !is_attachment("") && !is_attachment("attachments"));
        assert_eq!(download_host("https://www.a.test/x.zip"), "a.test");
        assert_eq!(download_host("blob:https://a.test/1-2"), "a.test");
        assert_eq!(download_host("data:text/plain,x"), "");
    }

    #[test]
    fn a_download_that_names_no_site_is_its_pages() {
        let view = stand_in();
        let key = Retained::as_ptr(&view) as usize;
        VIEWS.with(|v| v.borrow_mut().get_mut(&key).unwrap().host = Some("docs.test".into()));
        let nil = std::ptr::null_mut::<AnyObject>();
        // SAFETY: plain NSObjects in place of WebKit's; the delegate's own
        // methods, with their types.
        unsafe {
            let object: Retained<AnyObject> = msg_send_id![class!(NSObject), new];
            assert_eq!(started_by(&object, nil, "docs.test".into()), ("docs.test".into(), false));
            let object: Retained<AnyObject> = msg_send_id![class!(NSObject), new];
            let download = Download {
                view: key,
                pane: 7,
                object: object.clone(),
                from: "docs.test".into(),
                foreign: false,
                began: Instant::now(),
                decide: None,
                to: None,
            };
            DOWNLOADS.with(|d| d.borrow_mut().insert(1, download));
            let url: Retained<AnyObject> = msg_send_id![class!(NSURL), URLWithString: &*nsstring("data:text/plain,x")];
            let alloc: Allocated<AnyObject> = msg_send_id![class!(NSURLResponse), alloc];
            let response: Retained<AnyObject> = msg_send_id![
                alloc,
                initWithURL: &*url,
                MIMEType: std::ptr::null::<AnyObject>(),
                expectedContentLength: 1isize,
                textEncodingName: std::ptr::null::<AnyObject>()
            ];
            let done = RcBlock::new(|_: *mut AnyObject| {});
            let _: () = msg_send![
                &delegate().unwrap(),
                download: &*object,
                decideDestinationUsingResponse: &*response,
                suggestedFilename: &*nsstring("x.txt"),
                completionHandler: &*done
            ];
        }
        let events = take_events();
        let [Event::DownloadAsked { pane: 7, id: 1, host, name, foreign: false, .. }] = &events[..] else { panic!("{events:?}") };
        assert_eq!((host.as_str(), name.as_str()), ("docs.test", "x.txt"));
    }

    #[test]
    fn a_part_of_a_site_is_that_site() {
        assert!(same_site("a.test", "a.test") && same_site("files.a.test", "a.test") && same_site("a.test", "files.a.test"));
        assert!(!same_site("bada.test", "a.test") && !same_site("b.test", "a.test") && !same_site("", "a.test") && !same_site("", ""));
    }

    #[test]
    fn clearing_the_cache_leaves_what_sites_keep() {
        let kinds = |site, cache| {
            let all = ["Cookies", "DiskCache", "LocalStorage", "MemoryCache", "FetchCache", "ScreenTime", "NewKind"];
            let all = all.iter().map(|k| format!("WKWebsiteDataType{k}")).collect();
            data_types(all, site, cache).iter().map(|k| k["WKWebsiteDataType".len()..].to_string()).collect::<Vec<_>>()
        };
        assert_eq!(kinds(false, true), ["DiskCache", "MemoryCache"]);
        assert_eq!(kinds(true, false), ["Cookies", "LocalStorage", "FetchCache", "NewKind"]);
        assert_eq!(kinds(true, true).len(), 6);
        assert!(kinds(false, false).is_empty());
    }

    fn menu(ids: &[&str], under: Option<Option<&str>>) -> Vec<String> {
        let ids: Vec<String> = ids.iter().map(|id| if id.is_empty() { String::new() } else { format!("{MENU_PREFIX}{id}") }).collect();
        let rows: Vec<Row> = ids.iter().map(|id| if id.is_empty() { Row::Line } else { Row::Item(id) }).collect();
        let name = |slot: &Slot| match slot {
            Slot::Kept(i) => ids[*i][MENU_PREFIX.len()..].to_string(),
            Slot::AsTab(i) => format!("{} as tab", &ids[*i][MENU_PREFIX.len()..]),
            Slot::Save(i) => format!("{} to save", &ids[*i][MENU_PREFIX.len()..]),
            Slot::Own(own) => own.title().to_string(),
            Slot::Line => "-".to_string(),
        };
        page_menu(&rows, under).iter().map(name).collect()
    }

    #[test]
    fn a_pages_menu_opens_no_windows_and_saves_images_and_links() {
        let own = ["Copy Address", "Print\u{2026}", "View Source", "Inspect Element"];
        let link = ["OpenLink", "OpenLinkInNewWindow", "DownloadLinkedFile", "CopyLink", "", "ShareMenu"];
        let with = |first: &[&str]| first.iter().chain(&own).map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(menu(&link, Some(Some("https://a.test/"))), with(&["OpenLink", "Open Link in New Tab", "DownloadLinkedFile", "CopyLink", "-", "ShareMenu", "-"]));
        // Not known what is under the mouse: WebKit's own does it.
        assert_eq!(menu(&link, None), with(&["OpenLink", "OpenLinkInNewWindow as tab", "DownloadLinkedFile", "CopyLink", "-", "ShareMenu", "-"]));
        // A link no tab opens, and nothing to keep.
        assert_eq!(menu(&link, Some(Some("mailto:a@b.test"))), with(&["OpenLink", "CopyLink", "-", "ShareMenu", "-"]));
        assert_eq!(menu(&["OpenImageInNewWindow", "DownloadImage", "", "ShareMenu"], Some(None)), with(&["DownloadImage to save", "-", "ShareMenu", "-"]));
        // A video, whose entries all go, and with them the line.
        assert_eq!(menu(&["OpenMediaInNewWindow", "DownloadMedia", "", "ShareMenu"], Some(None)), with(&["ShareMenu", "-"]));
        assert_eq!(menu(&["Reload", ""], Some(None)), with(&["Reload", "-"]));
        // WebKit's inspector entry goes to the element: there is one of them.
        let last = menu(&["Reload", "", "InspectElement"], Some(None));
        assert_eq!(last, ["Reload", "-", "Copy Address", "Print\u{2026}", "View Source", "InspectElement"]);
    }

    #[test]
    fn only_the_persons_click_gets_the_whole_screen() {
        let after = |by_person, ends| Full { by_person, ends };
        assert!(after(false, false).gives_back(false), "nobody's click, or an agent's");
        assert!(!after(true, false).gives_back(false));
        assert!(after(true, false).gives_back(true), "an agent drives");
        // It was to end before it was there: that once.
        let mut full = after(true, true);
        assert!(full.gives_back(false) && !full.gives_back(false));
    }

    #[test]
    fn a_page_that_prints_waits_and_goes_on_once() {
        let view = stand_in();
        let key = Retained::as_ptr(&view);
        let said = std::rc::Rc::new(Cell::new(0));
        let prints = || {
            let into = said.clone();
            let done = RcBlock::new(move || into.set(into.get() + 1));
            // SAFETY: the delegate's own method, with its types.
            unsafe {
                let _: () = msg_send![
                    &delegate().unwrap(),
                    _webView: &*view,
                    printFrame: std::ptr::null::<AnyObject>(),
                    pdfFirstPageSize: Size { w: 0.0, h: 0.0 },
                    completionHandler: &*done
                ];
            }
        };
        take_events();
        prints();
        let [Event::PrintAsked { pane: 7, id }] = take_events()[..] else { panic!() };
        assert!(said.get() == 0 && !dialog_answer(id, Answer::Ok), "no dialog");
        assert!(print_over(id) && !print_over(id));
        assert_eq!(said.get(), 1);
        // Another page is there: the panel's end is no news then.
        prints();
        let [Event::PrintAsked { id, .. }] = take_events()[..] else { panic!() };
        withdraw(key, true);
        assert!(said.get() == 2 && !print_over(id));
        // Nobody answers for the page's dialogs.
        entry(key, |e| e.dialogs = false);
        take_events();
        prints();
        assert!(said.get() == 3 && take_events().is_empty());
        VIEWS.with(|v| v.borrow_mut().remove(&(key as usize)));
    }

    #[test]
    fn a_menu_entry_is_known_by_its_place() {
        for (i, item) in MenuItem::ALL.into_iter().enumerate() {
            assert_eq!(item as usize, i);
        }
    }

    #[test]
    fn what_was_counted_must_agree_with_what_was_found() {
        let counted = |json: &str, matched| matches_of(Ok(json.into()), matched);
        assert_eq!(counted("[3,17]", true), (Some(3), Some(17)));
        assert_eq!(counted("[null,17]", true), (None, Some(17)));
        assert_eq!(counted("[null,0]", false), (None, Some(0)));
        for (json, matched) in [("[null,0]", true), ("[1,2]", false), ("[null,null]", true), ("", true), ("{}", false)] {
            assert_eq!(counted(json, matched), (None, None), "{json}");
        }
        assert_eq!(matches_of(Err("gone".into()), true), (None, None));
        // What is looked for is a string of the script, whatever is in it.
        assert!(count_script("a\"); alert(\"\\").ends_with(r#"("a\"); alert(\"\\", 10000)"#));
    }

    #[test]
    fn a_text_is_cut_between_characters() {
        assert_eq!(cut("a\u{e9}b".into(), 2), "a");
        assert_eq!(cut("a\u{e9}b".into(), 3), "a\u{e9}");
        assert_eq!(cut("ab".into(), 9), "ab");
    }

    #[test]
    fn a_kept_state_comes_back_and_nothing_else_does() {
        // SAFETY: Foundation's messages, with the types they declare.
        unsafe {
            let bytes = b"history";
            let data: Retained<AnyObject> = msg_send_id![class!(NSData), dataWithBytes: bytes.as_ptr().cast::<c_void>(), length: bytes.len()];
            let kept = archive(&data).unwrap();
            assert_eq!(data_bytes(&unarchive(&kept).unwrap()).unwrap(), bytes);
            // Bytes that are damaged, and an archive of something else.
            for bad in [&b""[..], b"garbage", b"bplist00", &kept[..kept.len() / 2]] {
                assert!(unarchive(bad).is_none(), "{bad:?}");
            }
            for i in 0..kept.len() {
                let mut bad = kept.clone();
                bad[i] ^= 0xff;
                let _ = unarchive(&bad);
            }
            assert!(archive(&nsstring("text")).is_none());
            let text: Retained<AnyObject> = msg_send_id![
                class!(NSKeyedArchiver),
                archivedDataWithRootObject: &*nsstring("text"),
                requiringSecureCoding: Bool::YES,
                error: std::ptr::null_mut::<*mut AnyObject>()
            ];
            assert!(unarchive(&data_bytes(&text).unwrap()).is_none());
        }
    }

    #[test]
    fn a_load_that_was_stopped_did_not_fail() {
        assert_eq!(failure("NSURLErrorDomain", -999, "cancelled"), None);
        assert_eq!(failure("WebKitErrorDomain", 102, "Frame load interrupted"), None);
    }

    #[test]
    fn editing_keys_are_those_of_an_edit_menu() {
        assert_eq!(edit_action("c", true, false, false, false), Some("copy:"));
        assert_eq!(edit_action("v", true, false, false, false), Some("paste:"));
        assert_eq!(edit_action("Z", true, true, false, false), Some("redo:"));
        assert_eq!(edit_action("C", true, true, false, false), None);
        assert_eq!(edit_action("c", false, false, false, true), None);
        assert_eq!(edit_action("c", true, false, true, false), None);
        assert_eq!(edit_action("t", true, false, false, false), None);
    }

    #[test]
    fn sites_are_told_a_safari_version() {
        assert_eq!(agent_suffix(Some("26.6.2")), "Version/26.6.2 Safari/605.1.15");
        for bad in [None, Some(""), Some("beta"), Some("26 (x)")] {
            assert_eq!(agent_suffix(bad), "Version/18.6 Safari/605.1.15");
        }
    }

    /// The Objective-C side that needs no window: registering a class checks
    /// each method against its selector.
    #[test]
    fn the_classes_are_made_and_answer_their_selectors() {
        assert!(webkit());
        let (view, delegate) = (view_class().unwrap(), delegate_class().unwrap());
        assert!(view.responds_to(sel!(performKeyEquivalent:)));
        assert!(delegate.responds_to(sel!(webView:didFailProvisionalNavigation:withError:)));
        assert!(view.responds_to(sel!(willOpenMenu:withEvent:)));
        // A click on NyX takes the keys from the page with no word to NyX.
        let resigns = |class: &AnyClass| class.instance_method(sel!(resignFirstResponder)).unwrap().implementation() as usize;
        assert_ne!(resigns(view), resigns(view.superclass().unwrap()));
        assert!(delegate.responds_to(sel!(_webViewWebProcessDidBecomeUnresponsive:)));
        assert!(delegate.responds_to(sel!(_webViewWebProcessDidBecomeResponsive:)));
        assert!(delegate.responds_to(sel!(_webView:navigationDidFinishDocumentLoad:)));
        assert!(delegate.responds_to(sel!(_webView:printFrame:pdfFirstPageSize:completionHandler:)));
        assert!(delegate.responds_to(sel!(_webView:contextMenuDidCreateDownload:)));
        // The page's own Print and fullscreen buttons.
        let its = view.superclass().unwrap();
        for sel in [sel!(_printOperationWithPrintInfo:forFrame:), sel!(fullscreenState), sel!(closeAllMediaPresentationsWithCompletionHandler:), sel!(_setResourceLoadDelegate:)] {
            assert!(its.responds_to(sel), "{sel:?}");
        }
        assert!(its.responds_to(sel!(_networkRequestsInProgress)));
        assert!(delegate.responds_to(sel!(webView:resourceLoad:didReceiveResponse:)));
        assert!(delegate.responds_to(sel!(webView:resourceLoad:didSendRequest:)));
        assert!(delegate.responds_to(sel!(webView:resourceLoad:didCompleteWithError:response:)));
        let load = AnyClass::get("_WKResourceLoadInfo").unwrap();
        for sel in [sel!(resourceLoadID), sel!(resourceType), sel!(parentFrame)] {
            assert!(load.responds_to(sel), "{sel:?}");
        }
        assert!(delegate.responds_to(sel!(webView:navigationResponse:didBecomeDownload:)));
        assert!(delegate.responds_to(sel!(download:decideDestinationUsingResponse:suggestedFilename:completionHandler:)));
        assert!(delegate.responds_to(sel!(download:didReceiveAuthenticationChallenge:completionHandler:)));
        // Nothing is left to WebKit's own way, which is the Keychain.
        assert!(delegate.responds_to(sel!(webView:didReceiveAuthenticationChallenge:completionHandler:)));
        assert!(delegate.responds_to(sel!(_webCryptoMasterKeyForWebView:)));
        assert!(delegate.responds_to(sel!(_webCryptoMasterKeyForWebView:completionHandler:)));
        // WebKit has what an input method calls too, and takes the same.
        for sel in [sel!(setMarkedText:selectedRange:replacementRange:), sel!(unmarkText), sel!(insertText:replacementRange:)] {
            let (ours, its) = (view.instance_method(sel).unwrap(), view.superclass().unwrap().instance_method(sel).unwrap());
            assert_ne!(ours.implementation() as usize, its.implementation() as usize);
            assert_eq!(ours.arguments_count(), its.arguments_count());
            for i in 0..its.arguments_count() {
                assert_eq!(ours.argument_type(i).as_deref(), its.argument_type(i).as_deref(), "{sel:?} {i}");
            }
        }
        let store = store_delegate_class().unwrap();
        assert!(store.responds_to(sel!(webCryptoMasterKey:)));
        assert!(store.responds_to(sel!(didReceiveAuthenticationChallenge:completionHandler:)));
    }

    #[test]
    fn an_error_says_what_was_thrown_and_where() {
        // SAFETY: Foundation's messages, with the types they declare.
        unsafe {
            let error = |key: &str, value: &AnyObject| -> Retained<AnyObject> {
                let info: Retained<AnyObject> = msg_send_id![class!(NSDictionary), dictionaryWithObject: value, forKey: &*nsstring(key)];
                msg_send_id![class!(NSError), errorWithDomain: &*nsstring("NSURLErrorDomain"), code: -1003isize, userInfo: &*info]
            };
            let thrown = error("WKJavaScriptExceptionMessage", &nsstring("ReferenceError: x"));
            assert_eq!(error_text(&thrown), "ReferenceError: x");
            assert_eq!(error_url(&thrown), None);
            let plain = error("NSLocalizedDescription", &nsstring("No such host"));
            assert_eq!(error_text(&plain), "No such host");
            let url: Retained<AnyObject> = msg_send_id![class!(NSURL), URLWithString: &*nsstring("https://gone.test/a")];
            assert_eq!(error_url(&error("NSErrorFailingURLKey", &url)).as_deref(), Some("https://gone.test/a"));
        }
    }

    #[test]
    fn an_image_becomes_a_png() {
        // SAFETY: AppKit's messages, with the types they declare; drawing
        // nothing, the bitmap needs no window.
        unsafe {
            let alloc: Allocated<AnyObject> = msg_send_id![class!(NSImage), alloc];
            let gif = b"GIF89a\x01\x00\x01\x00\x80\x00\x00\x00\x00\x00\xff\xff\xff!\xf9\x04\x01\x00\x00\x00\x00,\x00\x00\x00\x00\x01\x00\x01\x00\x00\x02\x01D\x00;";
            let data: Retained<AnyObject> = msg_send_id![class!(NSData), dataWithBytes: gif.as_ptr().cast::<c_void>(), length: gif.len()];
            let image: Retained<AnyObject> = msg_send_id![alloc, initWithData: &*data];
            assert!(png_data(&image).unwrap().starts_with(b"\x89PNG\r\n"));
        }
    }
}
