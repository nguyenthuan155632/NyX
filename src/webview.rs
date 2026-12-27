//! The web views previews are shown in (see `preview`): a WKWebView over
//! a pane, above everything wgpu draws. This is the thin AppKit side; what
//! the pages hold, which keys a preview takes and where it goes are decided
//! elsewhere, in plain Rust.
//!
//! WebKit is loaded the first time a preview is shown, never at launch:
//! the framework is opened with `dlopen` and its classes looked up by name,
//! so launching NyX costs nothing more.
//!
//! What a preview may do:
//! - Every load whose URL is not `file:`, `data:`, `about:` or `blob:` is
//!   blocked by a content rule list (`preview::content_rules`); with
//!   `[preview] network = true`, HTML files go without it.
//! - Pages NyX writes run no JavaScript; HTML files do.
//! - Following a link: a web or mail link opens in the system's browser or
//!   mail app, as a ⌘-click in a pane does; a link to a local file in the
//!   page's directory goes there in place (HTML files) or opens the file
//!   in NyX (the pages NyX writes). Nothing else navigates. A link counts
//!   as followed only right after a real click in the view (see `Gate`):
//!   a script's `a.click()` opens nothing, and one click opens one thing.
//! - WebRTC is off in every preview, and an HTML file's frames lose it,
//!   and without the network WebSockets too, before their scripts run
//!   (`preview::guard_script`).
//! - New windows, downloads, file pickers, camera, microphone and
//!   JavaScript panels are refused. Cookies and storage are kept in
//!   memory only. There is no context menu, and nothing can be dragged out.
//! - The view never takes the keys: NyX's terminal view keeps them.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CString, c_void};
use std::fs::File;
use std::io::Read;
#[cfg(test)]
use std::io::Write as _;
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, Instant};

use block2::{Block, RcBlock};
use objc2::encode::{Encode, Encoding, RefEncode};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, msg_send_id, sel};

#[cfg(test)]
pub mod accounts;
mod apart;
#[cfg(test)]
pub mod asagent;
pub mod browser;
pub mod chrome;
pub mod filepanel;
#[cfg(test)]
pub mod compare;
#[cfg(test)]
pub mod framecosts;
pub mod pilotover;
#[cfg(test)]
pub mod pointshown;
#[cfg(test)]
pub mod phoneshown;
#[cfg(test)]
pub mod pilotshown;
#[cfg(test)]
pub mod testsite;
pub mod view;

pub use apart::{Apart, Store};

/// A rectangle in points, as AppKit takes it.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Frame {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

// SAFETY: laid out as CGRect: a CGPoint and a CGSize of two doubles each.
unsafe impl Encode for Frame {
    const ENCODING: Encoding = Encoding::Struct(
        "CGRect",
        &[Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]), Encoding::Struct("CGSize", &[f64::ENCODING, f64::ENCODING])],
    );
}

// SAFETY: a pointer to the same.
unsafe impl RefEncode for Frame {
    const ENCODING_REF: Encoding = Encoding::Pointer(&Frame::ENCODING);
}

/// What happened in the web views, for the app to act on.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The preview of this pane was clicked: the pane takes the focus.
    Clicked(u64),
    /// A web or mail link was followed: open it with the system's handler.
    OpenLink(String),
    /// A link to a local file in a page NyX wrote: open it in NyX.
    OpenFile(PathBuf),
    /// The content rules are compiled, or failed to (see `failed`):
    /// previews can load, or never will.
    Settled,
}

/// What a link or a load in a preview leads to.
#[derive(Clone, Debug, PartialEq)]
pub enum Policy {
    Allow,
    Cancel,
    /// Cancelled, and opened with the system's handler.
    OpenLink(String),
    /// Cancelled, and opened in NyX.
    OpenFile(PathBuf),
}

/// A navigation in a preview, as WebKit reports it.
#[derive(Clone, Debug, PartialEq)]
pub struct Navigation<'a> {
    /// The URL as text, and its file path when it is a `file:` URL.
    pub url: &'a str,
    pub path: Option<&'a Path>,
    /// The user clicked a link.
    pub clicked: bool,
    /// For the page itself rather than a frame in it, or a new window.
    pub main: bool,
}

/// What a preview's page is.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Page<'a> {
    /// A page NyX wrote, loaded at its directory.
    Generated,
    /// An HTML file shown as itself: the file it shows now.
    File(&'a Path),
}

/// Whether a navigation goes ahead, for a page whose directory is `root`.
/// Default deny: only what is listed here is allowed. `nav.clicked` must
/// mean a real click (see `Gate`).
pub fn decide(nav: &Navigation, root: &Path, page: Page) -> Policy {
    let scheme = nav.url.split_once(':').map(|(s, _)| s.to_ascii_lowercase()).unwrap_or_default();
    match scheme.as_str() {
        "http" | "https" | "mailto" if nav.clicked && nav.main => Policy::OpenLink(nav.url.to_string()),
        "file" => {
            let Some(path) = nav.path else {
                return Policy::Cancel;
            };
            // Symlinks and `..` worked out as the file system does.
            let (real, root) = (crate::preview::resolve(path), crate::preview::resolve(root));
            if !real.starts_with(&root) {
                return Policy::Cancel;
            }
            // Images and frames of the page.
            if !nav.main {
                return Policy::Allow;
            }
            // The page itself, loaded again or at an anchor: a page NyX
            // wrote loads at its directory, an HTML file is the one shown.
            let shown = match page {
                Page::Generated => root.clone(),
                Page::File(file) => crate::preview::resolve(file),
            };
            if real == shown {
                // A link to the folder of a page NyX wrote leads nowhere.
                let folder = nav.clicked && page == Page::Generated && !nav.url.contains('#');
                return if folder { Policy::Cancel } else { Policy::Allow };
            }
            // Anything else only when the user clicked a link to it.
            match page {
                _ if !nav.clicked => Policy::Cancel,
                Page::Generated if real.is_dir() => Policy::Cancel,
                Page::Generated => Policy::OpenFile(path.to_path_buf()),
                Page::File(_) => Policy::Allow,
            }
        }
        "about" | "blob" => Policy::Allow,
        "data" if !nav.main => Policy::Allow,
        _ => Policy::Cancel,
    }
}

/// How long after a real click WebKit may report the link it followed.
pub const CLICK_WINDOW: Duration = Duration::from_millis(1500);
/// Least time between two links opened outside NyX from one preview.
pub const OPEN_GAP: Duration = Duration::from_secs(1);

/// Tells a link the user clicked from one a script followed: WebKit calls
/// both "link activated". A real mouse press or release in the view arms
/// it; the first navigation after that, within `CLICK_WINDOW`, takes it.
/// Opening outside NyX is also held to one per `OPEN_GAP`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Gate {
    click: Option<Instant>,
    opened: Option<Instant>,
}

impl Gate {
    /// The mouse was pressed or released in the view, at `now`.
    pub fn clicked(&mut self, now: Instant) {
        self.click = Some(now);
    }

    /// Whether a link followed at `now` comes from a real click; the click
    /// is used up.
    pub fn take_click(&mut self, now: Instant) -> bool {
        self.click.take().is_some_and(|at| now.saturating_duration_since(at) <= CLICK_WINDOW)
    }

    /// Whether a link may open outside NyX at `now`; if so, it counts.
    pub fn may_open(&mut self, now: Instant) -> bool {
        if self.opened.is_some_and(|at| now.saturating_duration_since(at) < OPEN_GAP) {
            return false;
        }
        self.opened = Some(now);
        true
    }
}

/// Times a page may crash and be loaded again within `DEATH_SPAN`; past
/// that the preview stops (see `content_died`).
const MAX_DEATHS: usize = 2;
const DEATH_SPAN: Duration = Duration::from_secs(10);

/// Whether a page whose content process ended at `now` is loaded again,
/// given the earlier ends (`deaths`, kept to those within `DEATH_SPAN`).
fn may_revive(deaths: &mut Vec<Instant>, now: Instant) -> bool {
    deaths.retain(|&at| now.saturating_duration_since(at) < DEATH_SPAN);
    if deaths.len() >= MAX_DEATHS {
        return false;
    }
    deaths.push(now);
    true
}

/// Where a page was scrolled, and whether an image page showed its image
/// at its actual size.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
struct Spot {
    x: f64,
    y: f64,
    zoomed: bool,
}

/// The script that reads a `Spot`, and what it answers: "x,y,zoomed".
const READ_SPOT: &str = "[window.scrollX, window.scrollY, document.getElementById('zoom')?.checked ? 1 : 0].join(',')";

impl Spot {
    fn parse(text: &str) -> Option<Spot> {
        let mut parts = text.split(',').map(|p| p.trim().parse::<f64>().ok().filter(|v| v.is_finite()));
        let (x, y, zoomed) = (parts.next()??, parts.next()??, parts.next()??);
        Some(Spot { x: x.max(0.0), y: y.max(0.0), zoomed: zoomed != 0.0 })
    }

    /// The script that goes back to it.
    fn script(self) -> String {
        let zoom = if self.zoomed { "const z = document.getElementById('zoom'); if (z) z.checked = true; " } else { "" };
        format!("{zoom}window.scrollTo({}, {})", self.x, self.y)
    }
}

/// The background colour of a page NyX wrote that fills it (a CSV page),
/// from its `--bg` variable; `None` for a page that lets the window show
/// through.
fn page_background(html: &str) -> Option<[u8; 3]> {
    let body = html.find("<body class=\"")?;
    if !html[body..].starts_with("<body class=\"csv\"") {
        return None;
    }
    let at = html[..body].find("--bg: ")? + "--bg: ".len();
    let mut rgb = html[at..].split(';').next()?.split(' ').map(|n| n.parse::<u8>().ok());
    Some([rgb.next()??, rgb.next()??, rgb.next()??])
}

thread_local! {
    /// What each live web view (by address) shows.
    static VIEWS: RefCell<HashMap<usize, Entry>> = RefCell::new(HashMap::new());
    static EVENTS: RefCell<Vec<Event>> = const { RefCell::new(Vec::new()) };
    static WAKE: RefCell<Option<Box<dyn Fn()>>> = const { RefCell::new(None) };
    static RULES: RefCell<Rules> = const { RefCell::new(Rules::NotYet) };
    static CLASSES: Cell<Option<(&'static AnyClass, &'static AnyClass)>> = const { Cell::new(None) };
    static DELEGATE: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    static FILES: RefCell<Option<Retained<AnyObject>>> = const { RefCell::new(None) };
    /// The `nyx-file:` requests being answered, by task address: a number
    /// to tell a task from a later one at the same address, and the task.
    static TASKS: RefCell<HashMap<usize, Task>> = RefCell::new(HashMap::new());
    static TASK_COUNT: Cell<u64> = const { Cell::new(0) };
    /// Where the page of a view let go was, by pane and folder, for the
    /// view made again for it.
    static SPOTS: RefCell<HashMap<(u64, PathBuf), Spot>> = RefCell::new(HashMap::new());
}

/// A `nyx-file:` request being answered: its number, the flag that tells
/// its reader it was stopped, and the task.
type Task = (u64, Arc<AtomicBool>, Retained<AnyObject>);

struct Entry {
    pane: u64,
    root: PathBuf,
    generated: bool,
    /// The HTML file shown (not for the pages NyX writes): the one loaded,
    /// then the one a click went to.
    shown: Option<PathBuf>,
    gate: Gate,
    /// Where to go back to once the page loading now has loaded.
    restore: Option<Spot>,
    /// The page fills itself with this colour (see `page_background`): the
    /// view draws an opaque background once it has loaded.
    opaque: Option<[u8; 3]>,
    /// When its content process ended lately (see `may_revive`).
    deaths: Vec<Instant>,
    /// It ended too often: a notice shows instead, until it is reloaded.
    stopped: bool,
}

impl Entry {
    fn page(&self) -> Page<'_> {
        match (&self.shown, self.generated) {
            (Some(file), false) => Page::File(file),
            _ => Page::Generated,
        }
    }
}

enum Rules {
    NotYet,
    Compiling,
    Ready(Retained<AnyObject>),
    Failed,
}

/// `wake` is called (on the main thread) when there are events to take.
pub fn set_waker(wake: impl Fn() + 'static) {
    WAKE.with(|w| *w.borrow_mut() = Some(Box::new(wake)));
}

/// The events since the last call.
pub fn take_events() -> Vec<Event> {
    EVENTS.with(|e| std::mem::take(&mut *e.borrow_mut()))
}

fn push(event: Event) {
    EVENTS.with(|e| e.borrow_mut().push(event));
    WAKE.with(|w| {
        if let Some(wake) = w.borrow().as_ref() {
            wake();
        }
    });
}

static LOADED: std::sync::OnceLock<bool> = std::sync::OnceLock::new();

/// Loads WebKit, once. False when it cannot be had.
fn webkit() -> bool {
    *LOADED.get_or_init(|| {
        let path = c"/System/Library/Frameworks/WebKit.framework/WebKit";
        // SAFETY: a system framework, opened by its full path.
        let handle = unsafe { libc::dlopen(path.as_ptr(), libc::RTLD_LAZY) };
        !handle.is_null() && AnyClass::get("WKWebView").is_some()
    })
}

/// Whether previews can be shown now: WebKit loads and the content rules
/// are compiled. The first call starts compiling them; `Event::Settled`
/// follows once that is done. False for good when either fails. Call on the
/// main thread.
pub fn ready() -> bool {
    if !webkit() {
        return false;
    }
    let start = RULES.with(|r| matches!(*r.borrow(), Rules::NotYet));
    if start {
        RULES.with(|r| *r.borrow_mut() = Rules::Compiling);
        // SAFETY: on the main thread, as the caller promises.
        if !unsafe { compile_rules() } {
            RULES.with(|r| *r.borrow_mut() = Rules::Failed);
        }
    }
    RULES.with(|r| matches!(*r.borrow(), Rules::Ready(_)))
}

/// Whether previews were found not to work (WebKit or the rules failed).
/// Loads nothing: false until a preview was tried.
pub fn failed() -> bool {
    LOADED.get() == Some(&false) || RULES.with(|r| matches!(*r.borrow(), Rules::Failed))
}

/// The text of an NSString; `None` for another kind of object.
pub(crate) fn ns_text(object: &AnyObject) -> Option<String> {
    // SAFETY: messages every NSObject and NSString answer.
    unsafe {
        let is_string: bool = msg_send![object, isKindOfClass: class!(NSString)];
        if !is_string {
            return None;
        }
        let c: *const std::ffi::c_char = msg_send![object, UTF8String];
        (!c.is_null()).then(|| std::ffi::CStr::from_ptr(c).to_string_lossy().into_owned())
    }
}

pub(crate) fn nsstring(text: &str) -> Retained<AnyObject> {
    let text = CString::new(text.replace('\0', "")).unwrap_or_default();
    // SAFETY: a valid C string.
    unsafe { msg_send_id![class!(NSString), stringWithUTF8String: text.as_ptr()] }
}

/// `text` with each letter in one with its accents, as page texts are compared.
pub(crate) fn composed(text: &str) -> String {
    if text.chars().all(|c| c < '\u{300}') {
        return text.to_string();
    }
    // SAFETY: an NSString answers it with another.
    let whole: Retained<AnyObject> = unsafe { msg_send_id![&nsstring(text), precomposedStringWithCanonicalMapping] };
    ns_text(&whole).unwrap_or_else(|| text.to_string())
}

/// `text` with the accents of each letter after it, as characters of their own. From any
/// thread.
pub(crate) fn decomposed(text: &str) -> String {
    if text.is_ascii() {
        return text.to_string();
    }
    objc2::rc::autoreleasepool(|_| {
        // SAFETY: an NSString answers it with another.
        let apart: Retained<AnyObject> = unsafe { msg_send_id![&nsstring(text), decomposedStringWithCanonicalMapping] };
        ns_text(&apart).unwrap_or_else(|| text.to_string())
    })
}

/// A `file:` NSURL for `path`, any bytes in it kept.
unsafe fn file_url(path: &Path, dir: bool) -> Option<Retained<AnyObject>> {
    let bytes = CString::new(path.as_os_str().as_bytes()).ok()?;
    unsafe {
        msg_send_id![
            class!(NSURL),
            fileURLWithFileSystemRepresentation: bytes.as_ptr(),
            isDirectory: Bool::new(dir),
            relativeToURL: std::ptr::null::<AnyObject>()
        ]
    }
}

/// Compiles the content rules into a store in the temporary directory;
/// the result comes to the completion block on the main thread.
unsafe fn compile_rules() -> bool {
    unsafe {
        let Some(store_class) = AnyClass::get("WKContentRuleListStore") else {
            return false;
        };
        let dir = std::env::temp_dir().join(format!("nyx-preview-{}", libc::getuid()));
        let _ = std::fs::create_dir_all(&dir);
        let Some(url) = file_url(&dir, true) else {
            return false;
        };
        let store: Option<Retained<AnyObject>> = msg_send_id![store_class, storeWithURL: &*url];
        let Some(store) = store else {
            return false;
        };
        let json = nsstring(&crate::preview::content_rules());
        let id = nsstring("nyx-preview-offline");
        let done = RcBlock::new(|list: *mut AnyObject, error: *mut AnyObject| {
            let list = Retained::retain(list);
            let state = match list {
                Some(list) if error.is_null() => Rules::Ready(list),
                _ => {
                    eprintln!("nyx: cannot set up previews: the content rules did not compile");
                    Rules::Failed
                }
            };
            RULES.with(|r| *r.borrow_mut() = state);
            push(Event::Settled);
        });
        let _: () = msg_send![
            &store,
            compileContentRuleListForIdentifier: &*id,
            encodedContentRuleList: &*json,
            completionHandler: &*done
        ];
        true
    }
}

/// `NSWindowAbove`.
const ABOVE: isize = 1;
/// `WKUserScriptInjectionTimeAtDocumentStart`.
const AT_DOCUMENT_START: isize = 0;

/// A web view over a pane. Dropping it takes it off the window.
pub struct WebView {
    view: Retained<AnyObject>,
    frame: Cell<Option<Frame>>,
    hidden: Cell<bool>,
}

/// How to scroll a preview.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Scroll {
    LineUp,
    LineDown,
    PageUp,
    PageDown,
    Top,
    Bottom,
}

impl WebView {
    /// A web view for pane `pane`, over `content` (the window's content
    /// view), hidden until it has a frame. `root` is the directory its
    /// pages may read; `generated` for the pages NyX writes (no
    /// JavaScript, no background of its own), false for an HTML file;
    /// `network` lets an HTML file load from the network. `None` when
    /// previews are not ready (see `ready`) or WebKit refuses.
    pub fn new(content: &AnyObject, pane: u64, root: &Path, generated: bool, network: bool) -> Option<WebView> {
        let rules = RULES.with(|r| match &*r.borrow() {
            Rules::Ready(list) => Some(list.clone()),
            _ => None,
        })?;
        // SAFETY: on the main thread (only the main thread has a content
        // view to give); the messages are WebKit's and AppKit's, with the
        // argument types they declare.
        unsafe {
            let (view_class, _) = classes()?;
            let config: Retained<AnyObject> = msg_send_id![AnyClass::get("WKWebViewConfiguration")?, new];
            let store: Retained<AnyObject> = msg_send_id![AnyClass::get("WKWebsiteDataStore")?, nonPersistentDataStore];
            let _: () = msg_send![&config, setWebsiteDataStore: &*store];
            let page: Retained<AnyObject> = msg_send_id![AnyClass::get("WKWebpagePreferences")?, new];
            let _: () = msg_send![&page, setAllowsContentJavaScript: Bool::new(!generated)];
            let _: () = msg_send![&config, setDefaultWebpagePreferences: &*page];
            let prefs: Retained<AnyObject> = msg_send_id![&config, preferences];
            let _: () = msg_send![&prefs, setJavaScriptCanOpenWindowsAutomatically: Bool::NO];
            // WebRTC goes past the content rules: off, through WebKit's own
            // switch where this WebKit has it.
            let rtc: bool = msg_send![&prefs, respondsToSelector: sel!(_setPeerConnectionEnabled:)];
            if rtc {
                let _: () = msg_send![&prefs, _setPeerConnectionEnabled: Bool::NO];
            }
            // Sound and video wait for a click.
            let _: () = msg_send![&config, setMediaTypesRequiringUserActionForPlayback: usize::MAX];
            if generated {
                // Local images come through NyX, not as `file:` URLs, which
                // a page loaded from a string may not read.
                let files = files_handler()?;
                let scheme = nsstring(crate::preview::LOCAL_SCHEME);
                let _: () = msg_send![&config, setURLSchemeHandler: &*files, forURLScheme: &*scheme];
            }
            let controller: Retained<AnyObject> = msg_send_id![&config, userContentController];
            if generated || !network {
                let _: () = msg_send![&controller, addContentRuleList: &*rules];
            }
            if !generated {
                // Before the page's own scripts, in every frame.
                let source = nsstring(&crate::preview::guard_script(network));
                let alloc: Allocated<AnyObject> = msg_send_id![AnyClass::get("WKUserScript")?, alloc];
                let script: Retained<AnyObject> =
                    msg_send_id![alloc, initWithSource: &*source, injectionTime: AT_DOCUMENT_START, forMainFrameOnly: Bool::NO];
                let _: () = msg_send![&controller, addUserScript: &*script];
            }
            let alloc: Allocated<AnyObject> = msg_send_id![view_class, alloc];
            let view: Retained<AnyObject> = msg_send_id![alloc, initWithFrame: Frame::default(), configuration: &*config];
            if generated {
                // The window's glass shows through.
                let no: Retained<AnyObject> = msg_send_id![class!(NSNumber), numberWithBool: Bool::NO];
                let _: () = msg_send![&view, setValue: &*no, forKey: &*nsstring("drawsBackground")];
                let known: bool = msg_send![&view, respondsToSelector: sel!(setUnderPageBackgroundColor:)];
                if known {
                    let clear: Retained<AnyObject> = msg_send_id![class!(NSColor), clearColor];
                    let _: () = msg_send![&view, setUnderPageBackgroundColor: &*clear];
                }
            }
            let delegate = delegate()?;
            let _: () = msg_send![&view, setNavigationDelegate: &*delegate];
            let _: () = msg_send![&view, setUIDelegate: &*delegate];
            let _: () = msg_send![&view, setAllowsBackForwardNavigationGestures: Bool::NO];
            let _: () = msg_send![&view, setAllowsLinkPreview: Bool::NO];
            let _: () = msg_send![&view, setHidden: Bool::YES];
            let superview: Option<Retained<AnyObject>> = msg_send_id![content, superview];
            let superview = superview?;
            let _: () = msg_send![&superview, addSubview: &*view, positioned: ABOVE, relativeTo: content];
            let key = Retained::as_ptr(&view) as usize;
            let restore = SPOTS.with(|s| s.borrow_mut().remove(&(pane, root.to_path_buf())));
            let entry = Entry {
                pane,
                root: root.to_path_buf(),
                generated,
                shown: None,
                gate: Gate::default(),
                restore,
                opaque: None,
                deaths: Vec::new(),
                stopped: false,
            };
            VIEWS.with(|v| v.borrow_mut().insert(key, entry));
            Some(WebView { view, frame: Cell::new(None), hidden: Cell::new(true) })
        }
    }

    /// Puts the view at `frame`, in points from the top left of `content`
    /// (the window's content view), and shows or hides it.
    pub fn place(&self, content: &AnyObject, frame: Option<Frame>) {
        // SAFETY: on the main thread; AppKit's view messages.
        unsafe {
            match frame {
                Some(frame) if frame.w >= 1.0 && frame.h >= 1.0 => {
                    if self.frame.get() != Some(frame) {
                        self.frame.set(Some(frame));
                        let flipped: bool = msg_send![content, isFlipped];
                        let bounds: Frame = msg_send![content, bounds];
                        let local = if flipped { frame } else { Frame { y: bounds.h - frame.y - frame.h, ..frame } };
                        let superview: Option<Retained<AnyObject>> = msg_send_id![content, superview];
                        if let Some(superview) = superview {
                            let to: Frame = msg_send![content, convertRect: local, toView: &*superview];
                            let _: () = msg_send![&self.view, setFrame: to];
                        }
                    }
                    if self.hidden.replace(false) {
                        let _: () = msg_send![&self.view, setHidden: Bool::NO];
                    }
                }
                _ => {
                    if !self.hidden.replace(true) {
                        let _: () = msg_send![&self.view, setHidden: Bool::YES];
                        self.keep_spot();
                    }
                }
            }
        }
    }

    /// Hands `done` a picture of what it shows, on this thread.
    pub fn picture(&self, done: impl Fn(Option<browser::Taken>) + 'static) {
        // SAFETY: on the main thread; `view` is a live WKWebView.
        unsafe { browser::of_preview(&self.view, done) }
    }

    /// Shown now (placed and not hidden).
    pub fn visible(&self) -> bool {
        !self.hidden.get()
    }

    fn key(&self) -> usize {
        Retained::as_ptr(&self.view) as usize
    }

    /// Shows `html`, whose links and images are relative to `dir`. With
    /// `keep_scroll`, the page goes back to where it was scrolled, and an
    /// image page keeps the size its image was shown at.
    pub fn load_html(&self, html: &str, dir: &Path, keep_scroll: bool) {
        let opaque = page_background(html);
        let html = nsstring(html);
        let key = self.key();
        let was_stopped = entry(key as *mut _, |e| {
            e.opaque = opaque;
            std::mem::take(&mut e.stopped)
        })
        .unwrap_or(false);
        // SAFETY: on the main thread; WebKit's messages.
        unsafe {
            let Some(base) = file_url(dir, true) else {
                return;
            };
            if !keep_scroll || was_stopped {
                let _: Option<Retained<AnyObject>> = msg_send_id![&self.view, loadHTMLString: &*html, baseURL: &*base];
                return;
            }
            // Ask where it is, then load: the answer is kept to go back to
            // once the new page has loaded. A page still loading keeps the
            // place its last page had, not the top it is at for now.
            let view = self.view.clone();
            let done = RcBlock::new(move |value: *mut AnyObject, _error: *mut AnyObject| {
                let read = Retained::retain(value).and_then(|t| ns_text(&t)).and_then(|t| Spot::parse(&t));
                entry(key as *mut _, |e| e.restore = e.restore.or(read));
                let _: Option<Retained<AnyObject>> = msg_send_id![&view, loadHTMLString: &*html, baseURL: &*base];
            });
            self.evaluate(READ_SPOT, Some(&done));
        }
    }

    /// Shows the HTML file `file`, which may read the files under `root`.
    pub fn load_file(&self, file: &Path, root: &Path) {
        entry(self.key() as *mut _, |e| {
            e.shown = Some(file.to_path_buf());
            e.stopped = false;
        });
        // SAFETY: on the main thread; WebKit's messages.
        unsafe {
            let (Some(url), Some(access)) = (file_url(file, false), file_url(root, true)) else {
                return;
            };
            let _: Option<Retained<AnyObject>> = msg_send_id![&self.view, loadFileURL: &*url, allowingReadAccessToURL: &*access];
        }
    }

    /// Loads the page again, as it is on disk now. A preview stopped
    /// after its page crashed too often starts again.
    pub fn reload(&self) {
        let again = entry(self.key() as *mut _, |e| {
            e.deaths.clear();
            if std::mem::take(&mut e.stopped) { e.shown.clone().map(|f| (f, e.root.clone())) } else { None }
        })
        .flatten();
        if let Some((file, root)) = again {
            self.load_file(&file, &root);
            return;
        }
        // SAFETY: on the main thread.
        unsafe {
            let _: Option<Retained<AnyObject>> = msg_send_id![&self.view, reloadFromOrigin];
        }
    }

    /// Asks where the page is and keeps the answer for a view made again
    /// for the same pane and folder, should this one be let go.
    fn keep_spot(&self) {
        let Some((pane, root)) = entry(self.key() as *mut _, |e| (e.pane, e.root.clone())) else {
            return;
        };
        let done = RcBlock::new(move |value: *mut AnyObject, _error: *mut AnyObject| {
            // SAFETY: WebKit passes the script's answer, an NSString here.
            let read = unsafe { Retained::retain(value) }.and_then(|t| ns_text(&t)).and_then(|t| Spot::parse(&t));
            if let Some(spot) = read {
                SPOTS.with(|s| s.borrow_mut().insert((pane, root.clone()), spot));
            }
        });
        self.evaluate(READ_SPOT, Some(&done));
    }

    pub fn scroll(&self, how: Scroll) {
        let script = match how {
            Scroll::LineUp => "window.scrollBy(0, -40)",
            Scroll::LineDown => "window.scrollBy(0, 40)",
            Scroll::PageUp => "window.scrollBy(0, -Math.max(40, window.innerHeight - 40))",
            Scroll::PageDown => "window.scrollBy(0, Math.max(40, window.innerHeight - 40))",
            Scroll::Top => "window.scrollTo(0, 0)",
            Scroll::Bottom => "window.scrollTo(0, document.documentElement.scrollHeight)",
        };
        self.evaluate(script, None);
    }

    /// Runs `script` in WebKit's client world: it shares the page's
    /// document, not its scripts, and runs also where the page's own
    /// JavaScript is off.
    fn evaluate(&self, script: &str, done: Option<&Block<dyn Fn(*mut AnyObject, *mut AnyObject)>>) {
        // SAFETY: on the main thread; WebKit's messages (macOS 11 and
        // later, as WKContentWorld is).
        unsafe {
            let Some(world_class) = AnyClass::get("WKContentWorld") else {
                return;
            };
            let world: Retained<AnyObject> = msg_send_id![world_class, defaultClientWorld];
            let script = nsstring(script);
            let done = done.map_or(std::ptr::null(), |b| b as *const _);
            let _: () = msg_send![
                &self.view,
                evaluateJavaScript: &*script,
                inFrame: std::ptr::null::<AnyObject>(),
                inContentWorld: &*world,
                completionHandler: done
            ];
        }
    }

    /// Copies what is selected in the page.
    pub fn copy(&self) {
        // SAFETY: on the main thread; an NSResponder action.
        unsafe {
            let _: () = msg_send![&self.view, copy: std::ptr::null::<AnyObject>()];
        }
    }

    pub fn select_all(&self) {
        // SAFETY: on the main thread; an NSResponder action.
        unsafe {
            let _: () = msg_send![&self.view, selectAll: std::ptr::null::<AnyObject>()];
        }
    }

    /// Zooms the page; 1 is its own size.
    pub fn set_zoom(&self, zoom: f64) {
        // SAFETY: on the main thread; `pageZoom` is there from macOS 11.
        unsafe {
            let _: () = msg_send![&self.view, setPageZoom: zoom];
        }
    }
}

impl Drop for WebView {
    fn drop(&mut self) {
        let key = self.key();
        let gone = VIEWS.with(|v| v.borrow_mut().remove(&key));
        // Let go while on screen: its preview ended, so there is no place
        // to come back to.
        if let Some(gone) = gone.filter(|_| !self.hidden.get()) {
            SPOTS.with(|s| s.borrow_mut().remove(&(gone.pane, gone.root)));
        }
        // SAFETY: on the main thread, where web views are made and kept.
        unsafe {
            let _: () = msg_send![&self.view, stopLoading];
            let _: () = msg_send![&self.view, setNavigationDelegate: std::ptr::null::<AnyObject>()];
            let _: () = msg_send![&self.view, setUIDelegate: std::ptr::null::<AnyObject>()];
            let _: () = msg_send![&self.view, removeFromSuperview];
        }
    }
}

fn entry<T>(view: *mut AnyObject, f: impl FnOnce(&mut Entry) -> T) -> Option<T> {
    VIEWS.with(|v| v.borrow_mut().get_mut(&(view as usize)).map(f))
}

/// The web view class (a WKWebView that never takes the keys) and the
/// delegate class, made once.
fn classes() -> Option<(&'static AnyClass, &'static AnyClass)> {
    if let Some(c) = CLASSES.get() {
        return Some(c);
    }
    let made = (make_view_class()?, make_delegate_class()?);
    CLASSES.set(Some(made));
    Some(made)
}

fn delegate() -> Option<Retained<AnyObject>> {
    if let Some(d) = DELEGATE.with(|d| d.borrow().clone()) {
        return Some(d);
    }
    let (_, class) = classes()?;
    // SAFETY: a plain NSObject subclass.
    let made: Retained<AnyObject> = unsafe { msg_send_id![class, new] };
    DELEGATE.with(|d| *d.borrow_mut() = Some(made.clone()));
    Some(made)
}

extern "C" fn refuse(_this: &AnyObject, _sel: Sel) -> Bool {
    Bool::NO
}

extern "C" fn mouse_down(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    // SAFETY: `event` is the NSEvent AppKit passes; the superclass is
    // WKWebView, which handles it.
    unsafe {
        // ⌃-click would open the context menu.
        let flags: usize = msg_send![event, modifierFlags];
        const CONTROL: usize = 1 << 18;
        let pane = entry(this as *const _ as *mut _, |e| {
            if flags & CONTROL == 0 {
                e.gate.clicked(Instant::now());
            }
            e.pane
        });
        if let Some(pane) = pane {
            push(Event::Clicked(pane));
        }
        if flags & CONTROL != 0 {
            return;
        }
        // WebKit's own class, not `this.class()`'s parent, which may be
        // this class again under a subclass the runtime made.
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), mouseDown: event];
        }
    }
}

/// A real release of the mouse in the view: what follows may open a link.
extern "C" fn mouse_up(this: &AnyObject, _sel: Sel, event: *mut AnyObject) {
    entry(this as *const _ as *mut _, |e| e.gate.clicked(Instant::now()));
    // SAFETY: as in `mouse_down`.
    unsafe {
        if let Some(superclass) = AnyClass::get("WKWebView") {
            let _: () = msg_send![super(this, superclass), mouseUp: event];
        }
    }
}

extern "C" fn ignore_event(_this: &AnyObject, _sel: Sel, _event: *mut AnyObject) {}

extern "C" fn no_drag(_this: &AnyObject, _sel: Sel, _session: *mut AnyObject, _context: isize) -> usize {
    0
}

/// A WKWebView that refuses the keys, the context menu and drags out.
fn make_view_class() -> Option<&'static AnyClass> {
    let superclass = AnyClass::get("WKWebView")?;
    if let Some(made) = AnyClass::get("NyXPreviewWebView") {
        return Some(made);
    }
    let mut builder = ClassBuilder::new("NyXPreviewWebView", superclass)?;
    // SAFETY: each function has the signature its selector has in AppKit.
    unsafe {
        builder.add_method(sel!(acceptsFirstResponder), refuse as extern "C" fn(_, _) -> _);
        builder.add_method(sel!(becomeFirstResponder), refuse as extern "C" fn(_, _) -> _);
        builder.add_method(sel!(mouseDown:), mouse_down as extern "C" fn(_, _, _));
        builder.add_method(sel!(mouseUp:), mouse_up as extern "C" fn(_, _, _));
        builder.add_method(sel!(rightMouseDown:), ignore_event as extern "C" fn(_, _, _));
        builder.add_method(sel!(keyDown:), ignore_event as extern "C" fn(_, _, _));
        builder.add_method(
            sel!(draggingSession:sourceOperationMaskForDraggingContext:),
            no_drag as extern "C" fn(_, _, _, _) -> _,
        );
    }
    Some(builder.register())
}

type Decision = Block<dyn Fn(isize)>;

/// `WKNavigationActionPolicy` and `WKNavigationResponsePolicy`.
const CANCEL: isize = 0;
const ALLOW: isize = 1;
/// `WKNavigationTypeLinkActivated`.
const LINK_ACTIVATED: isize = 0;
/// `WKPermissionDecisionDeny`.
const DENY: isize = 2;

/// The URL of an NSURL as text, and its path when it is a file URL.
unsafe fn url_parts(url: *mut AnyObject) -> Option<(String, Option<PathBuf>)> {
    unsafe {
        let url = Retained::retain(url)?;
        let text: Option<Retained<AnyObject>> = msg_send_id![&url, absoluteString];
        let text = text.map(|t| {
            let c: *const std::ffi::c_char = msg_send![&t, UTF8String];
            if c.is_null() { String::new() } else { std::ffi::CStr::from_ptr(c).to_string_lossy().into_owned() }
        })?;
        let file: bool = msg_send![&url, isFileURL];
        let path = if file {
            let c: *const std::ffi::c_char = msg_send![&url, fileSystemRepresentation];
            (!c.is_null()).then(|| PathBuf::from(std::ffi::OsStr::from_bytes(std::ffi::CStr::from_ptr(c).to_bytes())))
        } else {
            None
        };
        Some((text, path))
    }
}

extern "C" fn decide_action(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, action: *mut AnyObject, handler: *mut Decision) {
    // SAFETY: WebKit passes a WKNavigationAction and a handler that must
    // be called once.
    unsafe {
        let policy = (|| {
            let request: Retained<AnyObject> = msg_send_id![action, request];
            let url: *mut AnyObject = msg_send![&request, URL];
            let (text, path) = url_parts(url)?;
            let kind: isize = msg_send![action, navigationType];
            let target: *mut AnyObject = msg_send![action, targetFrame];
            let main = target.is_null() || {
                let main: bool = msg_send![target, isMainFrame];
                main
            };
            entry(view, |e| {
                let now = Instant::now();
                // Only a link right after a real click counts as clicked.
                let clicked = kind == LINK_ACTIVATED && e.gate.take_click(now);
                let nav = Navigation { url: &text, path: path.as_deref(), clicked, main };
                match decide(&nav, &e.root, e.page()) {
                    Policy::OpenLink(_) if !e.gate.may_open(now) => Policy::Cancel,
                    Policy::Allow if clicked && main && !e.generated => {
                        // An HTML file goes to the file clicked: that one
                        // is the page shown now.
                        if let Some(path) = path.as_deref().filter(|_| text.starts_with("file:")) {
                            e.shown = Some(path.to_path_buf());
                        }
                        Policy::Allow
                    }
                    policy => policy,
                }
            })
        })()
        .unwrap_or(Policy::Cancel);
        let answer = match policy {
            Policy::Allow => ALLOW,
            Policy::Cancel => CANCEL,
            Policy::OpenLink(url) => {
                push(Event::OpenLink(url));
                CANCEL
            }
            Policy::OpenFile(path) => {
                push(Event::OpenFile(path));
                CANCEL
            }
        };
        if let Some(handler) = handler.as_ref() {
            handler.call((answer,));
        }
    }
}

extern "C" fn decide_response(_this: &AnyObject, _sel: Sel, _view: *mut AnyObject, response: *mut AnyObject, handler: *mut Decision) {
    // SAFETY: WebKit passes a WKNavigationResponse and a handler that
    // must be called once.
    unsafe {
        // What WebKit cannot show would be a download: refused.
        let shows: bool = msg_send![response, canShowMIMEType];
        if let Some(handler) = handler.as_ref() {
            handler.call((if shows { ALLOW } else { CANCEL },));
        }
    }
}

extern "C" fn did_finish(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, _navigation: *mut AnyObject) {
    let Some((spot, opaque)) = entry(view, |e| (e.restore.take(), e.opaque)) else {
        return;
    };
    // SAFETY: `view` is one of ours, alive while WebKit calls its delegate.
    unsafe {
        if let Some([r, g, b]) = opaque {
            // A page that fills itself: the view is opaque too, so it is
            // not blended over the window as it scrolls. Only now that the
            // page is drawn, so no white shows first.
            let yes: Retained<AnyObject> = msg_send_id![class!(NSNumber), numberWithBool: Bool::YES];
            let _: () = msg_send![view, setValue: &*yes, forKey: &*nsstring("drawsBackground")];
            let known: bool = msg_send![view, respondsToSelector: sel!(setUnderPageBackgroundColor:)];
            if known {
                let (r, g, b) = (f64::from(r) / 255.0, f64::from(g) / 255.0, f64::from(b) / 255.0);
                let color: Retained<AnyObject> = msg_send_id![class!(NSColor), colorWithSRGBRed: r, green: g, blue: b, alpha: 1.0f64];
                let _: () = msg_send![view, setUnderPageBackgroundColor: &*color];
            }
        }
        let Some(spot) = spot else {
            return;
        };
        let Some(world_class) = AnyClass::get("WKContentWorld") else {
            return;
        };
        let world: Retained<AnyObject> = msg_send_id![world_class, defaultClientWorld];
        let script = nsstring(&spot.script());
        let _: () = msg_send![
            view,
            evaluateJavaScript: &*script,
            inFrame: std::ptr::null::<AnyObject>(),
            inContentWorld: &*world,
            completionHandler: std::ptr::null::<c_void>()
        ];
    }
}

/// The page shown when a page crashed too often.
const STOPPED_PAGE: &str = "<!DOCTYPE html><html><head><meta charset=\"utf-8\">\
<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; style-src 'unsafe-inline'\">\
<style>:root { color-scheme: light dark; } html, body { background: Canvas; margin: 0; }\
body { min-height: 100vh; display: flex; flex-direction: column; align-items: center; justify-content: center;\
font: 15px/1.6 system-ui, -apple-system, sans-serif; color: CanvasText; text-align: center; }\
h1 { margin: 0 0 .4em; font-size: 17px; font-weight: 600; } p { margin: 0; opacity: .7; }</style></head>\
<body><h1>Preview stopped</h1><p>The page stopped working. \u{2318}R tries again.</p></body></html>";

extern "C" fn content_died(_this: &AnyObject, _sel: Sel, view: *mut AnyObject) {
    // Loaded again, unless it keeps dying: then a notice, until ⌘R.
    let Some(revive) = entry(view, |e| {
        let revive = may_revive(&mut e.deaths, Instant::now());
        e.stopped = !revive;
        revive
    }) else {
        return;
    };
    // SAFETY: `view` is one of ours.
    unsafe {
        if revive {
            let _: Option<Retained<AnyObject>> = msg_send_id![view, reload];
        } else {
            let html = nsstring(STOPPED_PAGE);
            let _: Option<Retained<AnyObject>> = msg_send_id![view, loadHTMLString: &*html, baseURL: std::ptr::null::<AnyObject>()];
        }
    }
}

extern "C" fn new_window(
    _this: &AnyObject,
    _sel: Sel,
    view: *mut AnyObject,
    _config: *mut AnyObject,
    action: *mut AnyObject,
    _features: *mut AnyObject,
) -> *mut AnyObject {
    // A link meant for a new window: a web link opens in the browser;
    // no window is made.
    // SAFETY: WebKit passes a WKNavigationAction.
    unsafe {
        let request: Retained<AnyObject> = msg_send_id![action, request];
        let url: *mut AnyObject = msg_send![&request, URL];
        let kind: isize = msg_send![action, navigationType];
        if let Some((text, path)) = url_parts(url) {
            let open = entry(view, |e| {
                let now = Instant::now();
                let clicked = kind == LINK_ACTIVATED && e.gate.take_click(now);
                let nav = Navigation { url: &text, path: path.as_deref(), clicked, main: true };
                match decide(&nav, &e.root, e.page()) {
                    Policy::OpenLink(url) if e.gate.may_open(now) => Some(url),
                    _ => None,
                }
            });
            if let Some(Some(url)) = open {
                push(Event::OpenLink(url));
            }
        }
    }
    std::ptr::null_mut()
}

extern "C" fn alert(_this: &AnyObject, _sel: Sel, _view: *mut AnyObject, _text: *mut AnyObject, _frame: *mut AnyObject, done: *mut Block<dyn Fn()>) {
    // SAFETY: the handler WebKit passes, called once.
    if let Some(done) = unsafe { done.as_ref() } {
        done.call(());
    }
}

extern "C" fn confirm(_this: &AnyObject, _sel: Sel, _view: *mut AnyObject, _text: *mut AnyObject, _frame: *mut AnyObject, done: *mut Block<dyn Fn(Bool)>) {
    // SAFETY: the handler WebKit passes, called once.
    if let Some(done) = unsafe { done.as_ref() } {
        done.call((Bool::NO,));
    }
}

extern "C" fn prompt(
    _this: &AnyObject,
    _sel: Sel,
    _view: *mut AnyObject,
    _text: *mut AnyObject,
    _default: *mut AnyObject,
    _frame: *mut AnyObject,
    done: *mut Block<dyn Fn(*mut AnyObject)>,
) {
    // SAFETY: the handler WebKit passes, called once.
    if let Some(done) = unsafe { done.as_ref() } {
        done.call((std::ptr::null_mut(),));
    }
}

extern "C" fn open_panel(_this: &AnyObject, _sel: Sel, _view: *mut AnyObject, _params: *mut AnyObject, _frame: *mut AnyObject, done: *mut Block<dyn Fn(*mut AnyObject)>) {
    // SAFETY: the handler WebKit passes, called once.
    if let Some(done) = unsafe { done.as_ref() } {
        done.call((std::ptr::null_mut(),));
    }
}

extern "C" fn media(
    _this: &AnyObject,
    _sel: Sel,
    _view: *mut AnyObject,
    _origin: *mut AnyObject,
    _frame: *mut AnyObject,
    _kind: isize,
    done: *mut Decision,
) {
    // SAFETY: the handler WebKit passes, called once.
    if let Some(done) = unsafe { done.as_ref() } {
        done.call((DENY,));
    }
}

/// The navigation and UI delegate of every preview.
fn make_delegate_class() -> Option<&'static AnyClass> {
    if let Some(made) = AnyClass::get("NyXPreviewDelegate") {
        return Some(made);
    }
    let mut builder = ClassBuilder::new("NyXPreviewDelegate", class!(NSObject))?;
    // SAFETY: each function has the signature its selector has in WebKit's
    // WKNavigationDelegate and WKUIDelegate.
    unsafe {
        builder.add_method(
            sel!(webView:decidePolicyForNavigationAction:decisionHandler:),
            decide_action as extern "C" fn(_, _, _, _, _),
        );
        builder.add_method(
            sel!(webView:decidePolicyForNavigationResponse:decisionHandler:),
            decide_response as extern "C" fn(_, _, _, _, _),
        );
        builder.add_method(sel!(webView:didFinishNavigation:), did_finish as extern "C" fn(_, _, _, _));
        builder.add_method(sel!(webViewWebContentProcessDidTerminate:), content_died as extern "C" fn(_, _, _));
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
            sel!(webView:runOpenPanelWithParameters:initiatedByFrame:completionHandler:),
            open_panel as extern "C" fn(_, _, _, _, _, _),
        );
        builder.add_method(
            sel!(webView:requestMediaCapturePermissionForOrigin:initiatedByFrame:type:decisionHandler:),
            media as extern "C" fn(_, _, _, _, _, _, _),
        );
    }
    Some(builder.register())
}

/// Largest file served to a page.
const MAX_SERVED: u64 = 256 << 20;
/// Most bytes read for pages and not yet handed to WebKit, over all
/// requests; a request waits while more would be.
const MAX_IN_FLIGHT: u64 = 512 << 20;
/// Threads that read the files pages ask for.
const READERS: usize = 4;
/// How much of a file tells what kind of image it is.
const SNIFF: usize = 1024;

/// The image a page whose folder is `root` may load as `path`, opened: a
/// regular file whose real path (the one of the file opened, so a symlink
/// swapped meanwhile changes nothing) is in `root` or under it, with an
/// image's extension and an image's first bytes, of at most `MAX_SERVED`
/// bytes. With its size, and its MIME type, from what it holds.
fn open_image(path: &Path, root: &Path) -> Option<(File, u64, &'static str)> {
    use std::os::unix::fs::{FileExt, OpenOptionsExt};
    let root = root.canonicalize().ok()?;
    // Not blocking: a FIFO would hang the reader.
    let file = std::fs::OpenOptions::new().read(true).custom_flags(libc::O_NONBLOCK).open(path).ok()?;
    let real = real_path(&file)?;
    let meta = file.metadata().ok()?;
    if !real.starts_with(&root) || !meta.is_file() || meta.len() > MAX_SERVED {
        return None;
    }
    crate::preview::image_mime(&real)?;
    let mut head = [0u8; SNIFF];
    let n = file.read_at(&mut head, 0).ok()?;
    let mime = crate::preview::sniff_image(&head[..n])?;
    Some((file, meta.len(), mime))
}

/// Where an open file is, as the file system has it now (`F_GETPATH`).
fn real_path(file: &File) -> Option<PathBuf> {
    use std::os::fd::AsRawFd;
    let mut buf = vec![0u8; libc::PATH_MAX as usize + 1];
    // SAFETY: F_GETPATH writes a C string of at most MAXPATHLEN bytes
    // into the buffer, which has room for that.
    let ok = unsafe { libc::fcntl(file.as_raw_fd(), libc::F_GETPATH, buf.as_mut_ptr()) } == 0;
    let len = buf.iter().position(|&b| b == 0)?;
    buf.truncate(len);
    ok.then(|| PathBuf::from(std::ffi::OsString::from(std::ffi::OsStr::from_bytes(&buf))))
}

/// The bytes of the image a page whose folder is `root` may load as
/// `path` (see `open_image`), and their MIME type.
#[cfg(test)]
fn servable(path: &Path, root: &Path) -> Option<(Vec<u8>, &'static str)> {
    let (file, len, mime) = open_image(path, root)?;
    Some((read_all(file, len)?, mime))
}

/// Up to `len` bytes of `file` from its start: a file grown since is not
/// read past what it was.
fn read_all(file: File, len: u64) -> Option<Vec<u8>> {
    let mut bytes = Vec::with_capacity(len as usize);
    file.take(len).read_to_end(&mut bytes).ok()?;
    Some(bytes)
}

/// The bytes read for pages and not yet handed to WebKit.
static IN_FLIGHT: (Mutex<u64>, Condvar) = (Mutex::new(0), Condvar::new());

/// Waits until `len` more bytes may be read, and counts them; a file
/// alone larger than the cap waits for nothing else to be in flight.
fn reserve(len: u64) {
    let (lock, freed) = &IN_FLIGHT;
    let mut used = lock.lock().unwrap_or_else(|e| e.into_inner());
    while *used > 0 && *used + len > MAX_IN_FLIGHT {
        used = freed.wait(used).unwrap_or_else(|e| e.into_inner());
    }
    *used += len;
}

fn release(len: u64) {
    let (lock, freed) = &IN_FLIGHT;
    let mut used = lock.lock().unwrap_or_else(|e| e.into_inner());
    *used = used.saturating_sub(len);
    freed.notify_all();
}

/// A request to read, for the reader threads.
struct Job {
    key: usize,
    count: u64,
    stopped: Arc<AtomicBool>,
    path: Option<PathBuf>,
    root: Option<PathBuf>,
}

/// The queue of the reader threads, started when first needed; `None`
/// when no thread could be started.
fn readers() -> Option<&'static Mutex<std::sync::mpsc::SyncSender<Job>>> {
    static QUEUE: std::sync::OnceLock<Option<Mutex<std::sync::mpsc::SyncSender<Job>>>> = std::sync::OnceLock::new();
    QUEUE
        .get_or_init(|| {
            let (send, receive) = std::sync::mpsc::sync_channel::<Job>(4096);
            let receive = Arc::new(Mutex::new(receive));
            let mut started = 0;
            for _ in 0..READERS {
                let receive = receive.clone();
                let spawned = std::thread::Builder::new().name("nyx-preview-file".into()).spawn(move || {
                    loop {
                        let job = receive.lock().unwrap_or_else(|e| e.into_inner()).recv();
                        match job {
                            Ok(job) => serve(job),
                            Err(_) => return,
                        }
                    }
                });
                started += usize::from(spawned.is_ok());
            }
            (started > 0).then(|| Mutex::new(send))
        })
        .as_ref()
}

/// On a reader thread: reads what `job` asks for, unless its task was
/// stopped, and sends it to the main thread.
fn serve(job: Job) {
    let file = if job.stopped.load(Ordering::Relaxed) {
        None
    } else {
        job.path.zip(job.root).and_then(|(path, root)| {
            let (file, len, mime) = open_image(&path, &root)?;
            reserve(len);
            match read_all(file, len) {
                Some(bytes) => Some((bytes, mime)),
                None => {
                    release(len);
                    None
                }
            }
        })
    };
    let served = Box::new(Served { key: job.key, count: job.count, file });
    // SAFETY: the main queue, and a context `answer` takes back.
    unsafe { dispatch_async_f(&raw const _dispatch_main_q, Box::into_raw(served).cast(), answer) };
}

fn files_handler() -> Option<Retained<AnyObject>> {
    if let Some(h) = FILES.with(|f| f.borrow().clone()) {
        return Some(h);
    }
    let class = match AnyClass::get("NyXPreviewFiles") {
        Some(class) => class,
        None => {
            let mut builder = ClassBuilder::new("NyXPreviewFiles", class!(NSObject))?;
            if let Some(proto) = objc2::runtime::AnyProtocol::get("WKURLSchemeHandler") {
                builder.add_protocol(proto);
            }
            // SAFETY: the signatures of WKURLSchemeHandler's two methods.
            unsafe {
                builder.add_method(sel!(webView:startURLSchemeTask:), start_task as extern "C" fn(_, _, _, _));
                builder.add_method(sel!(webView:stopURLSchemeTask:), stop_task as extern "C" fn(_, _, _, _));
            }
            builder.register()
        }
    };
    // SAFETY: a plain NSObject subclass.
    let made: Retained<AnyObject> = unsafe { msg_send_id![class, new] };
    FILES.with(|f| *f.borrow_mut() = Some(made.clone()));
    Some(made)
}

/// A file read for a task, on its way back to the main thread; its bytes
/// count as in flight until then.
struct Served {
    key: usize,
    count: u64,
    file: Option<(Vec<u8>, &'static str)>,
}

extern "C" fn start_task(_this: &AnyObject, _sel: Sel, view: *mut AnyObject, task: *mut AnyObject) {
    // SAFETY: WebKit passes a live WKURLSchemeTask, on the main thread.
    unsafe {
        let Some(task) = Retained::retain(task) else {
            return;
        };
        let request: Retained<AnyObject> = msg_send_id![&task, request];
        let url: *mut AnyObject = msg_send![&request, URL];
        let text = url_parts(url).map(|(text, _)| text).unwrap_or_default();
        // Only a URL NyX signed names a file (see `preview::local_url`).
        let path = crate::preview::local_path(&text);
        let root = entry(view, |e| e.root.clone());
        let key = Retained::as_ptr(&task) as usize;
        let count = TASK_COUNT.get() + 1;
        TASK_COUNT.set(count);
        let stopped = Arc::new(AtomicBool::new(false));
        TASKS.with(|t| t.borrow_mut().insert(key, (count, stopped.clone(), task)));
        let job = Job { key, count, stopped, path, root };
        // A full queue or no reader: a 404.
        let queued = readers().is_some_and(|q| q.lock().is_ok_and(|q| q.try_send(job).is_ok()));
        if !queued {
            let served = Box::new(Served { key, count, file: None });
            answer(Box::into_raw(served).cast());
        }
    }
}

extern "C" fn stop_task(_this: &AnyObject, _sel: Sel, _view: *mut AnyObject, task: *mut AnyObject) {
    // A stopped task must not be answered; its file need not be read.
    if let Some((_, stopped, _)) = TASKS.with(|t| t.borrow_mut().remove(&(task as usize))) {
        stopped.store(true, Ordering::Relaxed);
    }
}

#[repr(C)]
struct DispatchQueue([u8; 0]);

unsafe extern "C" {
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_async_f(queue: *const DispatchQueue, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

/// Gives back bytes counted in flight when dropped.
struct Release(u64);

impl Drop for Release {
    fn drop(&mut self) {
        if self.0 > 0 {
            release(self.0);
        }
    }
}

/// On the main thread: the file read for a task, or a 404, to WebKit,
/// unless the task was stopped meanwhile.
extern "C" fn answer(context: *mut c_void) {
    // SAFETY: `context` is the `Served` boxed by `start_task`.
    let served = unsafe { Box::from_raw(context.cast::<Served>()) };
    // The bytes are WebKit's (copied into NSData below) or dropped now.
    let _release = Release(served.file.as_ref().map_or(0, |(bytes, _)| bytes.len() as u64));
    let task = TASKS.with(|t| {
        let mut t = t.borrow_mut();
        if t.get(&served.key).is_some_and(|(count, _, _)| *count == served.count) { t.remove(&served.key) } else { None }
    });
    let Some((_, _, task)) = task else {
        return;
    };
    // SAFETY: the task is live (not stopped); the messages are
    // WKURLSchemeTask's and Foundation's.
    unsafe {
        let request: Retained<AnyObject> = msg_send_id![&task, request];
        let url: Retained<AnyObject> = msg_send_id![&request, URL];
        match &served.file {
            Some((bytes, mime)) => {
                let alloc: Allocated<AnyObject> = msg_send_id![class!(NSURLResponse), alloc];
                let response: Retained<AnyObject> = msg_send_id![
                    alloc,
                    initWithURL: &*url,
                    MIMEType: &*nsstring(mime),
                    expectedContentLength: bytes.len() as isize,
                    textEncodingName: std::ptr::null::<AnyObject>()
                ];
                let data: Retained<AnyObject> =
                    msg_send_id![class!(NSData), dataWithBytes: bytes.as_ptr().cast::<c_void>(), length: bytes.len()];
                let _: () = msg_send![&task, didReceiveResponse: &*response];
                let _: () = msg_send![&task, didReceiveData: &*data];
            }
            None => {
                let alloc: Allocated<AnyObject> = msg_send_id![class!(NSHTTPURLResponse), alloc];
                let response: Option<Retained<AnyObject>> = msg_send_id![
                    alloc,
                    initWithURL: &*url,
                    statusCode: 404isize,
                    HTTPVersion: std::ptr::null::<AnyObject>(),
                    headerFields: std::ptr::null::<AnyObject>()
                ];
                if let Some(response) = response {
                    let _: () = msg_send![&task, didReceiveResponse: &*response];
                }
            }
        }
        let _: () = msg_send![&task, didFinish];
    }
}

/// Pixel width and height of the image at `path`, as ImageIO reads them
/// (turned as the image's orientation says); `None` when it cannot.
/// ImageIO is opened when first needed. Safe to call on any thread.
pub fn image_size(path: &Path) -> Option<(u32, u32)> {
    type CFTypeRef = *const c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        fn CFURLCreateFromFileSystemRepresentation(alloc: CFTypeRef, buf: *const u8, len: isize, dir: u8) -> CFTypeRef;
        fn CFRelease(cf: CFTypeRef);
        fn CFDictionaryGetValue(dict: CFTypeRef, key: CFTypeRef) -> CFTypeRef;
        fn CFNumberGetValue(number: CFTypeRef, kind: isize, out: *mut c_void) -> u8;
        fn CFStringCreateWithCString(alloc: CFTypeRef, text: *const std::ffi::c_char, encoding: u32) -> CFTypeRef;
    }
    type Create = unsafe extern "C" fn(CFTypeRef, CFTypeRef) -> CFTypeRef;
    type Properties = unsafe extern "C" fn(CFTypeRef, usize, CFTypeRef) -> CFTypeRef;
    static FNS: std::sync::OnceLock<Option<(usize, usize)>> = std::sync::OnceLock::new();
    let &(create, properties) = FNS
        .get_or_init(|| {
            // SAFETY: a system framework opened by its full path, and two
            // of its functions looked up by name.
            unsafe {
                let handle = libc::dlopen(c"/System/Library/Frameworks/ImageIO.framework/ImageIO".as_ptr(), libc::RTLD_LAZY);
                if handle.is_null() {
                    return None;
                }
                let create = libc::dlsym(handle, c"CGImageSourceCreateWithURL".as_ptr());
                let properties = libc::dlsym(handle, c"CGImageSourceCopyPropertiesAtIndex".as_ptr());
                (!create.is_null() && !properties.is_null()).then_some((create as usize, properties as usize))
            }
        })
        .as_ref()?;
    // SAFETY: the functions have the C signatures ImageIO and Core
    // Foundation declare; every object created here is released.
    unsafe {
        let create: Create = std::mem::transmute::<usize, Create>(create);
        let properties: Properties = std::mem::transmute::<usize, Properties>(properties);
        let bytes = path.as_os_str().as_bytes();
        let url = CFURLCreateFromFileSystemRepresentation(std::ptr::null(), bytes.as_ptr(), bytes.len() as isize, 0);
        if url.is_null() {
            return None;
        }
        let source = create(url, std::ptr::null());
        CFRelease(url);
        if source.is_null() {
            return None;
        }
        let props = properties(source, 0, std::ptr::null());
        CFRelease(source);
        if props.is_null() {
            return None;
        }
        let number = |key: &std::ffi::CStr| -> Option<i64> {
            const UTF8: u32 = 0x0800_0100;
            const SINT64: isize = 4;
            let key = CFStringCreateWithCString(std::ptr::null(), key.as_ptr(), UTF8);
            if key.is_null() {
                return None;
            }
            let value = CFDictionaryGetValue(props, key);
            CFRelease(key);
            let mut out: i64 = 0;
            (!value.is_null() && CFNumberGetValue(value, SINT64, (&raw mut out).cast()) != 0).then_some(out)
        };
        let (w, h, turn) = (number(c"PixelWidth"), number(c"PixelHeight"), number(c"Orientation"));
        CFRelease(props);
        let (w, h) = (u32::try_from(w?).ok()?, u32::try_from(h?).ok()?);
        // Orientations 5 to 8 are turned a quarter.
        Some(if matches!(turn, Some(5..=8)) { (h, w) } else { (w, h) })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn nav<'a>(url: &'a str, path: Option<&'a Path>, clicked: bool, main: bool) -> Navigation<'a> {
        Navigation { url, path, clicked, main }
    }

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("nyx-nav-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir.canonicalize().unwrap()
    }

    /// An HTML file's page, showing `/w/docs/index.html`.
    fn index() -> Page<'static> {
        Page::File(Path::new("/w/docs/index.html"))
    }

    #[test]
    fn web_links_open_outside_only_when_clicked() {
        let root = Path::new("/w/docs");
        for page in [Page::Generated, index()] {
            let link = |url| decide(&nav(url, None, true, true), root, page);
            assert_eq!(link("https://example.com/a?b#c"), Policy::OpenLink("https://example.com/a?b#c".into()));
            assert_eq!(link("http://x"), Policy::OpenLink("http://x".into()));
            assert_eq!(link("mailto:a@b.c"), Policy::OpenLink("mailto:a@b.c".into()));
            // Loads the page makes by itself (a redirect, a frame, a
            // refresh) go nowhere.
            for (clicked, main) in [(false, true), (true, false), (false, false)] {
                assert_eq!(decide(&nav("https://evil.test/x", None, clicked, main), root, page), Policy::Cancel);
            }
            for url in ["javascript:alert(1)", "ftp://x/y", "x-apple-helpviewer://a", "tel:123", "nyx://a", "", "file"] {
                assert_eq!(link(url), Policy::Cancel, "{url}");
                assert_eq!(decide(&nav(url, None, false, true), root, page), Policy::Cancel, "{url}");
            }
            assert_eq!(decide(&nav("data:text/html,<b>x", None, true, true), root, page), Policy::Cancel);
            assert_eq!(decide(&nav("data:image/png;base64,AA", None, false, false), root, page), Policy::Allow);
            assert_eq!(decide(&nav("about:blank", None, false, false), root, page), Policy::Allow);
        }
    }

    #[test]
    fn local_files_stay_in_their_directory() {
        let root = Path::new("/w/docs");
        let file = |p: &'static str, clicked, page| decide(&nav("file:///x", Some(Path::new(p)), clicked, true), root, page);
        // The page itself loads; so do its images and frames.
        assert_eq!(file("/w/docs", false, Page::Generated), Policy::Allow);
        assert_eq!(file("/w/docs/index.html", false, index()), Policy::Allow);
        assert_eq!(decide(&nav("file:///w/docs/a.png", Some(Path::new("/w/docs/img/a.png")), false, false), root, Page::Generated), Policy::Allow);
        // Outside the directory: nothing, also by `..`.
        assert_eq!(file("/etc/passwd", false, index()), Policy::Cancel);
        assert_eq!(file("/w/docs/../secret.txt", true, index()), Policy::Cancel);
        assert_eq!(file("/w/docsx/a.html", true, index()), Policy::Cancel);
        assert_eq!(decide(&nav("file:///etc/passwd", Some(Path::new("/etc/passwd")), false, false), root, Page::Generated), Policy::Cancel);
        assert_eq!(decide(&nav("file:///", None, true, true), root, Page::Generated), Policy::Cancel);
        // A clicked link: an HTML file goes there in place; a page NyX
        // wrote opens the file in NyX.
        assert_eq!(file("/w/docs/b.html", true, index()), Policy::Allow);
        assert_eq!(file("/w/docs/sub/c.md", true, Page::Generated), Policy::OpenFile("/w/docs/sub/c.md".into()));
        // An anchor in the page.
        assert_eq!(decide(&nav("file:///w/docs/#intro", Some(Path::new("/w/docs")), true, true), root, Page::Generated), Policy::Allow);
        assert_eq!(decide(&nav("file:///w/docs/index.html#a", Some(Path::new("/w/docs/index.html")), false, true), root, index()), Policy::Allow);
        // Not clicked: no other file, in either kind of page.
        assert_eq!(file("/w/docs/sub/c.md", false, Page::Generated), Policy::Cancel);
        assert_eq!(decide(&nav("file:///w/docs/b.html#a", Some(Path::new("/w/docs/b.html")), false, true), root, index()), Policy::Cancel);
    }

    /// The docs: HTML files "cannot go to other pages on their own". A
    /// navigation no click started (`location = ...`) goes only to the
    /// file shown.
    #[test]
    fn an_html_file_cannot_go_to_another_page_without_a_click() {
        let root = Path::new("/w/docs");
        let first = Navigation { url: "file:///w/docs/index.html", path: Some(Path::new("/w/docs/index.html")), clicked: false, main: true };
        assert_eq!(decide(&first, root, index()), Policy::Allow, "the page itself must load");
        let scripted = Navigation { url: "file:///w/docs/secret.txt", path: Some(Path::new("/w/docs/secret.txt")), clicked: false, main: true };
        assert_eq!(decide(&scripted, root, index()), Policy::Cancel);
        // Its frames still load.
        let frame = Navigation { main: false, ..scripted };
        assert_eq!(decide(&frame, root, index()), Policy::Allow);
    }

    /// A script's `a.click()` is "link activated" too: only a navigation
    /// right after a real click counts as one, once; links open outside
    /// at most once a second.
    #[test]
    fn only_a_real_click_opens_a_link_and_only_once() {
        let t = Instant::now();
        let mut gate = Gate::default();
        // No click: nothing.
        assert!(!gate.take_click(t));
        gate.clicked(t);
        assert!(gate.take_click(t + Duration::from_millis(30)));
        // Used up.
        assert!(!gate.take_click(t + Duration::from_millis(40)));
        // Too late after the click.
        gate.clicked(t);
        assert!(!gate.take_click(t + CLICK_WINDOW + Duration::from_millis(1)));
        // Opening outside: one a second.
        assert!(gate.may_open(t));
        assert!(!gate.may_open(t + Duration::from_millis(500)));
        assert!(gate.may_open(t + OPEN_GAP));
        // An HTML file's scripted link is not a click: `decide` sees none.
        let scripted = nav("https://evil.test/", None, gate.take_click(t), true);
        assert_eq!(decide(&scripted, Path::new("/w"), index()), Policy::Cancel);
    }

    #[test]
    fn a_page_that_keeps_crashing_stops() {
        let t = Instant::now();
        let mut deaths = Vec::new();
        assert!(may_revive(&mut deaths, t));
        assert!(may_revive(&mut deaths, t + Duration::from_secs(1)));
        assert!(!may_revive(&mut deaths, t + Duration::from_secs(2)));
        assert!(!may_revive(&mut deaths, t + Duration::from_secs(3)));
        // Long after, it may again.
        assert!(may_revive(&mut deaths, t + Duration::from_secs(30)));
    }

    #[test]
    fn where_a_page_was_is_read_and_gone_back_to() {
        assert_eq!(Spot::parse("12.5,340,1"), Some(Spot { x: 12.5, y: 340.0, zoomed: true }));
        assert_eq!(Spot::parse("0,0,0"), Some(Spot::default()));
        assert_eq!(Spot::parse("-3,10,0"), Some(Spot { x: 0.0, y: 10.0, zoomed: false }));
        for bad in ["", "1,2", "a,b,c", "NaN,1,0", "1,inf,0"] {
            assert_eq!(Spot::parse(bad), None, "{bad}");
        }
        assert_eq!(Spot { x: 1.0, y: 2.0, zoomed: false }.script(), "window.scrollTo(1, 2)");
        assert!(Spot { x: 0.0, y: 0.0, zoomed: true }.script().contains("z.checked = true"));
        // A page still loading keeps the place of the last one.
        let pending = Some(Spot { x: 0.0, y: 900.0, zoomed: false });
        assert_eq!(pending.or(Some(Spot::default())), pending);
    }

    #[test]
    fn only_csv_pages_are_opaque() {
        let look = crate::preview::Look {
            fg: [1; 3],
            bg: [10, 20, 30],
            dim: [1; 3],
            accent: [1; 3],
            palette: [[1; 3]; 16],
            mono: "Menlo".into(),
            mono_size: 13.0,
        };
        let csv = crate::preview::csv_page(b"a\n1\n", false, &look);
        assert_eq!(page_background(&csv), Some([10, 20, 30]));
        assert_eq!(page_background(&crate::preview::markdown_page("<body class=\"csv\">", &look)), None);
        assert_eq!(page_background("<html>"), None);
    }

    #[test]
    fn frames_encode_as_cgrect() {
        assert_eq!(Frame::ENCODING.to_string(), "{CGRect={CGPoint=dd}{CGSize=dd}}");
    }

    /// First bytes of a real image of each kind, by extension.
    fn image_bytes(name: &str) -> &'static [u8] {
        match name.rsplit('.').next().unwrap().to_ascii_lowercase().as_str() {
            "png" => b"\x89PNG\r\n\x1a\n rest",
            "gif" => b"GIF89a rest",
            "svg" => b"<svg xmlns=\"http://www.w3.org/2000/svg\"/>",
            "heic" => b"\0\0\0\x18ftypheic\0\0\0\0",
            _ => b"\xFF\xD8\xFF\xE0 rest",
        }
    }

    #[test]
    fn pages_get_only_images_in_their_folder() {
        let dir = scratch("serve");
        let docs = dir.join("docs");
        std::fs::create_dir_all(docs.join("img")).unwrap();
        let names = ["a b #1?.png", "ảnh 100%.gif", "x.svg", "y.heic", "img/z.JPG"];
        for n in names {
            std::fs::write(docs.join(n), image_bytes(n)).unwrap();
        }
        std::fs::write(dir.join("secret.png"), image_bytes("png")).unwrap();
        std::fs::write(docs.join("notes.txt"), b"x").unwrap();
        // Named as an image, holding something else.
        std::fs::write(docs.join("fake.png"), b"<html>not an image</html>").unwrap();
        std::os::unix::fs::symlink(dir.join("secret.png"), docs.join("link.png")).unwrap();
        std::os::unix::fs::symlink(docs.join("x.svg"), docs.join("inside.svg")).unwrap();
        for n in names {
            // Through the URL the page asks for, as WebKit hands it over.
            let url = crate::preview::local_url(&docs.join(n));
            let path = crate::preview::local_path(&url).unwrap();
            assert_eq!(servable(&path, &docs).map(|s| s.0), Some(image_bytes(n).to_vec()), "{n}");
        }
        assert_eq!(servable(&docs.join("x.svg"), &docs).unwrap().1, "image/svg+xml");
        assert_eq!(servable(&docs.join("img/z.JPG"), &docs).unwrap().1, "image/jpeg");
        assert_eq!(servable(&docs.join("y.heic"), &docs).unwrap().1, "image/heic");
        assert!(servable(&docs.join("inside.svg"), &docs).is_some());
        // A FIFO is not waited on.
        let fifo = docs.join("pipe.png");
        let c = CString::new(fifo.as_os_str().as_bytes()).unwrap();
        // SAFETY: a valid C path.
        assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
        for out in [
            dir.join("secret.png"),
            docs.join("../secret.png"),
            docs.join("img/../../secret.png"),
            docs.join("link.png"),
            docs.join("notes.txt"),
            docs.join("fake.png"),
            docs.join("gone.png"),
            docs.join("img"),
            fifo,
        ] {
            assert_eq!(servable(&out, &docs), None, "{}", out.display());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }

    /// The MIME type comes from the file itself, not from the name asked
    /// for: `a.png -> notes.txt` is not served.
    #[test]
    fn a_symlinked_image_name_does_not_serve_another_kind_of_file() {
        let dir = scratch("mime");
        std::fs::write(dir.join("notes.txt"), "not an image").unwrap();
        std::os::unix::fs::symlink(dir.join("notes.txt"), dir.join("a.png")).unwrap();
        // Nor a real image under another name.
        std::fs::write(dir.join("photo.txt"), image_bytes("png")).unwrap();
        std::os::unix::fs::symlink(dir.join("photo.txt"), dir.join("b.png")).unwrap();
        let served = servable(&dir.join("a.png"), &dir);
        let other = servable(&dir.join("b.png"), &dir);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(served, None, "served as {served:?}");
        assert_eq!(other, None);
    }

    /// A file grown after it was opened is served as it was.
    #[test]
    fn a_growing_file_is_read_as_it_was_when_opened() {
        let dir = scratch("grow");
        let p = dir.join("g.png");
        std::fs::write(&p, image_bytes("png")).unwrap();
        let (file, len, _) = open_image(&p, &dir).unwrap();
        std::fs::OpenOptions::new().append(true).open(&p).unwrap().write_all(&[0; 4096]).unwrap();
        let bytes = read_all(file, len).unwrap();
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(bytes, image_bytes("png"));
    }

    /// A Markdown link through a symlink in the folder (`docs/up -> ..`)
    /// leads outside: a click opens nothing, an HTML file goes nowhere.
    #[test]
    fn a_link_through_a_symlink_does_not_open_a_file_outside_the_folder() {
        let dir = scratch("symlink");
        let docs = dir.join("docs");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::write(dir.join("secret.md"), "outside").unwrap();
        std::os::unix::fs::symlink(&dir, docs.join("up")).unwrap();
        let target = docs.join("up/secret.md");
        assert!(target.exists());
        let url = crate::preview::file_url(&target);
        let nav = Navigation { url: &url, path: Some(&target), clicked: true, main: true };
        let index = docs.join("index.html");
        let generated = decide(&nav, &docs, Page::Generated);
        let html = decide(&nav, &docs, Page::File(&index));
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(generated, Policy::Cancel, "a page NyX wrote opens {} in NyX", target.display());
        assert_eq!(html, Policy::Cancel, "an HTML file navigates to {}", target.display());
    }

    /// `..` after a symlink: by name it stays in, on disk it goes out.
    #[test]
    fn dot_dot_after_a_symlink_is_worked_out_as_the_file_system_does() {
        let dir = scratch("dotdot");
        let docs = dir.join("docs");
        let deep = dir.join("elsewhere/deep");
        std::fs::create_dir_all(&docs).unwrap();
        std::fs::create_dir_all(&deep).unwrap();
        std::fs::write(dir.join("elsewhere/secret.md"), "outside").unwrap();
        std::os::unix::fs::symlink(&deep, docs.join("d")).unwrap();
        // docs/d/../secret.md is elsewhere/secret.md on disk.
        let target = docs.join("d/../secret.md");
        let on_disk = target.exists();
        let nav = Navigation { url: "file:///x", path: Some(&target), clicked: true, main: true };
        let policy = decide(&nav, &docs, Page::Generated);
        // A file not there yet, under a real folder in `docs`, is inside.
        std::fs::create_dir_all(docs.join("sub")).unwrap();
        let new = docs.join("sub/new.md");
        let fresh = decide(&Navigation { url: "file:///x", path: Some(&new), clicked: true, main: true }, &docs, Page::Generated);
        let _ = std::fs::remove_dir_all(&dir);
        assert!(on_disk);
        assert_eq!(policy, Policy::Cancel);
        assert_eq!(fresh, Policy::OpenFile(new));
    }

    /// Foundation's view of a folder whose name has precomposed (NFC)
    /// letters, as `decide` gets it back from WebKit: the path must come
    /// back as given, or the page never loads.
    #[test]
    fn an_nfc_folder_survives_the_nsurl_round_trip() {
        let dir = scratch("nfc");
        // "ảnh mèo", precomposed.
        let docs = dir.join("\u{1ea3}nh m\u{e8}o");
        std::fs::create_dir_all(&docs).unwrap();
        let back = unsafe {
            let url = file_url(&docs, true).unwrap();
            url_parts(Retained::as_ptr(&url) as *mut AnyObject).unwrap()
        };
        let path = back.1.unwrap();
        let nav = Navigation { url: &back.0, path: Some(&path), clicked: false, main: true };
        let policy = decide(&nav, &docs, Page::Generated);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(policy, Policy::Allow, "{} came back as {}", docs.display(), path.display());
    }
}
