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
//! Everything here runs on the main thread, where web views live, but for what
//! is made of pictures (see `make`).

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

use super::chrome;
use super::Store;
use super::{ABOVE, ALLOW, AT_DOCUMENT_START, CANCEL, Decision, Frame};
use super::{DENY, LINK_ACTIVATED};
use super::{file_url, may_revive, ns_text, nsstring, url_parts, webkit};
use crate::input;
use crate::pagescript::Points;
use crate::webmarks::{Area, COLOURS, Marks};
use crate::webpictures::{Made, Wait, Work};

mod answers;
mod delegate;
mod downloads;
mod keys;
mod loads;
mod looks;
mod menu;
mod navigation;
mod page;
mod pictures;
mod policy;
mod script;
mod snapshot;
mod store;
mod tools;
mod window;
#[cfg(test)]
mod tests;

pub use answers::*;
use delegate::*;
pub use downloads::*;
pub use keys::*;
pub(super) use loads::*;
use looks::*;
use menu::*;
use navigation::*;
pub use pictures::*;
pub use policy::*;
pub(super) use script::*;
pub use snapshot::*;
pub use store::*;
use tools::*;
pub(super) use window::*;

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
    /// Pilot is open over the page: the pointer is there, in points from the
    /// top left, or it left.
    PilotMoved { pane: u64, at: Option<(f64, f64)> },
    /// And it was pressed there. The page knows nothing of that.
    PilotPressed { pane: u64, at: (f64, f64) },
    /// What Pilot follows in the page is elsewhere now.
    PilotSees { pane: u64, seen: crate::pagescript::pilot::Seen },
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
    /// What became by itself of what an agent points at, which the script calls
    /// `n` (see `pagescript::point`).
    Points { pane: u64, n: u64, points: Points },
    /// A picture was taken (see `Browser::shot`), or could not be.
    Shot { pane: u64, tag: u64, taken: Option<Taken> },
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

/// A web view pages are browsed in, over a pane. Dropping it takes it off
/// the window.
pub struct Browser {
    view: Retained<AnyObject>,
    pane: u64,
    /// Where what sites keep of it goes; held for as long as the view is there.
    store: Store,
    /// Where it is in its superview.
    frame: Cell<Option<Frame>>,
    hidden: Cell<bool>,
    /// Out of sight it is beside the window, not hidden (see `works_unseen`).
    works: Cell<bool>,
}
