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
//!   in NyX (the pages NyX writes). Nothing else navigates.
//! - New windows, downloads, file pickers, camera, microphone and
//!   JavaScript panels are refused. Cookies and storage are kept in
//!   memory only. There is no context menu, and nothing can be dragged out.
//! - The view never takes the keys: NyX's terminal view keeps them.

use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::ffi::{CString, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::{Path, PathBuf};

use block2::{Block, RcBlock};
use objc2::encode::{Encode, Encoding};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject, Bool, ClassBuilder, Sel};
use objc2::{class, msg_send, msg_send_id, sel};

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

/// Whether a navigation goes ahead, for a page whose directory is `root`;
/// `generated` for the pages NyX writes, false for an HTML file shown as
/// itself. Default deny: only what is listed here is allowed.
pub fn decide(nav: &Navigation, root: &Path, generated: bool) -> Policy {
    let scheme = nav.url.split_once(':').map(|(s, _)| s.to_ascii_lowercase()).unwrap_or_default();
    match scheme.as_str() {
        "http" | "https" | "mailto" if nav.clicked && nav.main => Policy::OpenLink(nav.url.to_string()),
        "file" => {
            let Some(path) = nav.path.filter(|p| inside(p, root)) else {
                return Policy::Cancel;
            };
            // The page itself (a page NyX wrote loads at its directory),
            // or an anchor in it.
            let same = path == root || nav.url.contains('#') && !nav.clicked;
            if !nav.main || !nav.clicked || same {
                return Policy::Allow;
            }
            if generated {
                return if path.is_dir() { Policy::Cancel } else { Policy::OpenFile(path.to_path_buf()) };
            }
            Policy::Allow
        }
        "about" | "blob" => Policy::Allow,
        "data" if !nav.main => Policy::Allow,
        _ => Policy::Cancel,
    }
}

/// `path` is `root` or under it, by name, `..` worked out.
fn inside(path: &Path, root: &Path) -> bool {
    let mut parts: Vec<&std::ffi::OsStr> = Vec::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                parts.pop();
            }
            std::path::Component::Normal(p) => parts.push(p),
            _ => {}
        }
    }
    let clean: PathBuf = std::iter::once(std::ffi::OsStr::new("/")).chain(parts).collect();
    clean.starts_with(root)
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
    static TASKS: RefCell<HashMap<usize, (u64, Retained<AnyObject>)>> = RefCell::new(HashMap::new());
    static TASK_COUNT: Cell<u64> = const { Cell::new(0) };
}

struct Entry {
    pane: u64,
    root: PathBuf,
    generated: bool,
    /// Where to scroll once the page loading now has loaded.
    restore: Option<f64>,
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

fn nsstring(text: &str) -> Retained<AnyObject> {
    let text = CString::new(text.replace('\0', "")).unwrap_or_default();
    // SAFETY: a valid C string.
    unsafe { msg_send_id![class!(NSString), stringWithUTF8String: text.as_ptr()] }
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
            // Sound and video wait for a click.
            let _: () = msg_send![&config, setMediaTypesRequiringUserActionForPlayback: usize::MAX];
            if generated {
                // Local images come through NyX, not as `file:` URLs, which
                // a page loaded from a string may not read.
                let files = files_handler()?;
                let scheme = nsstring(crate::preview::LOCAL_SCHEME);
                let _: () = msg_send![&config, setURLSchemeHandler: &*files, forURLScheme: &*scheme];
            }
            if generated || !network {
                let content: Retained<AnyObject> = msg_send_id![&config, userContentController];
                let _: () = msg_send![&content, addContentRuleList: &*rules];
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
            VIEWS.with(|v| v.borrow_mut().insert(key, Entry { pane, root: root.to_path_buf(), generated, restore: None }));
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
                    }
                }
            }
        }
    }

    /// Shown now (placed and not hidden).
    pub fn visible(&self) -> bool {
        !self.hidden.get()
    }

    /// Shows `html`, whose links and images are relative to `dir`. With
    /// `keep_scroll`, the page goes back to where it was scrolled.
    pub fn load_html(&self, html: &str, dir: &Path, keep_scroll: bool) {
        let html = nsstring(html);
        // SAFETY: on the main thread; WebKit's messages.
        unsafe {
            let Some(base) = file_url(dir, true) else {
                return;
            };
            if !keep_scroll {
                let _: Option<Retained<AnyObject>> = msg_send_id![&self.view, loadHTMLString: &*html, baseURL: &*base];
                return;
            }
            // Ask where it is scrolled, then load: the answer is kept to
            // scroll back once the new page has loaded.
            let view = self.view.clone();
            let done = RcBlock::new(move |value: *mut AnyObject, _error: *mut AnyObject| {
                let y = Retained::retain(value).map(|n| -> f64 { msg_send![&n, doubleValue] }).filter(|y| y.is_finite() && *y > 0.0);
                let key = Retained::as_ptr(&view) as usize;
                VIEWS.with(|v| {
                    if let Some(entry) = v.borrow_mut().get_mut(&key) {
                        entry.restore = y;
                    }
                });
                let _: Option<Retained<AnyObject>> = msg_send_id![&view, loadHTMLString: &*html, baseURL: &*base];
            });
            self.evaluate("window.scrollY", Some(&done));
        }
    }

    /// Shows the HTML file `file`, which may read the files under `root`.
    pub fn load_file(&self, file: &Path, root: &Path) {
        // SAFETY: on the main thread; WebKit's messages.
        unsafe {
            let (Some(url), Some(access)) = (file_url(file, false), file_url(root, true)) else {
                return;
            };
            let _: Option<Retained<AnyObject>> = msg_send_id![&self.view, loadFileURL: &*url, allowingReadAccessToURL: &*access];
        }
    }

    /// Loads the page again, as it is on disk now.
    pub fn reload(&self) {
        // SAFETY: on the main thread.
        unsafe {
            let _: Option<Retained<AnyObject>> = msg_send_id![&self.view, reloadFromOrigin];
        }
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
        let key = Retained::as_ptr(&self.view) as usize;
        VIEWS.with(|v| v.borrow_mut().remove(&key));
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
        if let Some(pane) = entry(this as *const _ as *mut _, |e| e.pane) {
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
            let nav = Navigation { url: &text, path: path.as_deref(), clicked: kind == LINK_ACTIVATED, main };
            entry(view, |e| decide(&nav, &e.root, e.generated))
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
    let Some(Some(y)) = entry(view, |e| e.restore.take()) else {
        return;
    };
    // SAFETY: `view` is one of ours, alive while WebKit calls its delegate.
    unsafe {
        let Some(world_class) = AnyClass::get("WKContentWorld") else {
            return;
        };
        let world: Retained<AnyObject> = msg_send_id![world_class, defaultClientWorld];
        let script = nsstring(&format!("window.scrollTo(0, {y})"));
        let _: () = msg_send![
            view,
            evaluateJavaScript: &*script,
            inFrame: std::ptr::null::<AnyObject>(),
            inContentWorld: &*world,
            completionHandler: std::ptr::null::<c_void>()
        ];
    }
}

extern "C" fn content_died(_this: &AnyObject, _sel: Sel, view: *mut AnyObject) {
    // SAFETY: `view` is one of ours.
    unsafe {
        let _: Option<Retained<AnyObject>> = msg_send_id![view, reload];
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
            let nav = Navigation { url: &text, path: path.as_deref(), clicked: kind == LINK_ACTIVATED, main: true };
            if let Some(Policy::OpenLink(url)) = entry(view, |e| decide(&nav, &e.root, e.generated)) {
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

/// The file a page whose folder is `root` may load as `path`: a regular
/// image file in `root` or under it, symlinks and `..` resolved, of at
/// most `MAX_SERVED` bytes, with its MIME type.
pub fn servable(path: &Path, root: &Path) -> Option<(PathBuf, &'static str)> {
    let mime = crate::preview::image_mime(path)?;
    let (real, root) = (path.canonicalize().ok()?, root.canonicalize().ok()?);
    let meta = std::fs::metadata(&real).ok()?;
    (real.starts_with(&root) && meta.is_file() && meta.len() <= MAX_SERVED).then_some((real, mime))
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

/// A file read for a task, on its way back to the main thread.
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
        let path = crate::preview::local_path(&text);
        let root = entry(view, |e| e.root.clone());
        let key = Retained::as_ptr(&task) as usize;
        let count = TASK_COUNT.get() + 1;
        TASK_COUNT.set(count);
        TASKS.with(|t| t.borrow_mut().insert(key, (count, task)));
        let read = move || {
            let file = path.zip(root).and_then(|(path, root)| {
                let (real, mime) = servable(&path, &root)?;
                Some((std::fs::read(real).ok()?, mime))
            });
            let served = Box::new(Served { key, count, file });
            dispatch_async_f(&raw const _dispatch_main_q, Box::into_raw(served).cast(), answer);
        };
        if std::thread::Builder::new().name("nyx-preview-file".into()).spawn(read).is_err() {
            let served = Box::new(Served { key, count, file: None });
            answer(Box::into_raw(served).cast());
        }
    }
}

extern "C" fn stop_task(_this: &AnyObject, _sel: Sel, _view: *mut AnyObject, task: *mut AnyObject) {
    // A stopped task must not be answered.
    TASKS.with(|t| t.borrow_mut().remove(&(task as usize)));
}

#[repr(C)]
struct DispatchQueue([u8; 0]);

unsafe extern "C" {
    static _dispatch_main_q: DispatchQueue;
    fn dispatch_async_f(queue: *const DispatchQueue, context: *mut c_void, work: extern "C" fn(*mut c_void));
}

/// On the main thread: the file read for a task, or a 404, to WebKit,
/// unless the task was stopped meanwhile.
extern "C" fn answer(context: *mut c_void) {
    // SAFETY: `context` is the `Served` boxed by `start_task`.
    let served = unsafe { Box::from_raw(context.cast::<Served>()) };
    let task = TASKS.with(|t| {
        let mut t = t.borrow_mut();
        if t.get(&served.key).is_some_and(|(count, _)| *count == served.count) { t.remove(&served.key) } else { None }
    });
    let Some((_, task)) = task else {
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

    #[test]
    fn web_links_open_outside_only_when_clicked() {
        let root = Path::new("/w/docs");
        for generated in [true, false] {
            let link = |url| decide(&nav(url, None, true, true), root, generated);
            assert_eq!(link("https://example.com/a?b#c"), Policy::OpenLink("https://example.com/a?b#c".into()));
            assert_eq!(link("http://x"), Policy::OpenLink("http://x".into()));
            assert_eq!(link("mailto:a@b.c"), Policy::OpenLink("mailto:a@b.c".into()));
            // Loads the page makes by itself (a redirect, a frame, a
            // refresh) go nowhere.
            for (clicked, main) in [(false, true), (true, false), (false, false)] {
                assert_eq!(decide(&nav("https://evil.test/x", None, clicked, main), root, generated), Policy::Cancel);
            }
            for url in ["javascript:alert(1)", "ftp://x/y", "x-apple-helpviewer://a", "tel:123", "nyx://a", "", "file"] {
                assert_eq!(link(url), Policy::Cancel, "{url}");
                assert_eq!(decide(&nav(url, None, false, true), root, generated), Policy::Cancel, "{url}");
            }
            assert_eq!(decide(&nav("data:text/html,<b>x", None, true, true), root, generated), Policy::Cancel);
            assert_eq!(decide(&nav("data:image/png;base64,AA", None, false, false), root, generated), Policy::Allow);
            assert_eq!(decide(&nav("about:blank", None, false, false), root, generated), Policy::Allow);
        }
    }

    #[test]
    fn local_files_stay_in_their_directory() {
        let root = Path::new("/w/docs");
        let file = |p: &'static str, clicked, generated| decide(&nav("file:///x", Some(Path::new(p)), clicked, true), root, generated);
        // The page itself loads; so do its images and frames.
        assert_eq!(file("/w/docs", false, true), Policy::Allow);
        assert_eq!(file("/w/docs/index.html", false, false), Policy::Allow);
        assert_eq!(decide(&nav("file:///w/docs/a.png", Some(Path::new("/w/docs/img/a.png")), false, false), root, true), Policy::Allow);
        // Outside the directory: nothing, also by `..`.
        assert_eq!(file("/etc/passwd", false, false), Policy::Cancel);
        assert_eq!(file("/w/docs/../secret.txt", true, false), Policy::Cancel);
        assert_eq!(file("/w/docsx/a.html", true, false), Policy::Cancel);
        assert_eq!(decide(&nav("file:///etc/passwd", Some(Path::new("/etc/passwd")), false, false), root, true), Policy::Cancel);
        assert_eq!(decide(&nav("file:///", None, true, true), root, true), Policy::Cancel);
        // A clicked link: an HTML file goes there in place; a page NyX
        // wrote opens the file in NyX.
        assert_eq!(file("/w/docs/b.html", true, false), Policy::Allow);
        assert_eq!(file("/w/docs/sub/c.md", true, true), Policy::OpenFile("/w/docs/sub/c.md".into()));
        // An anchor in the page.
        assert_eq!(decide(&nav("file:///w/docs/#intro", Some(Path::new("/w/docs")), true, true), root, true), Policy::Allow);
    }

    #[test]
    fn frames_encode_as_cgrect() {
        assert_eq!(Frame::ENCODING.to_string(), "{CGRect={CGPoint=dd}{CGSize=dd}}");
    }

    #[test]
    fn pages_get_only_images_in_their_folder() {
        let dir = std::env::temp_dir().join(format!("nyx-serve-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let docs = dir.join("docs");
        std::fs::create_dir_all(docs.join("img")).unwrap();
        let names = ["a b #1?.png", "ảnh 100%.gif", "x.svg", "y.heic", "img/z.JPG"];
        for n in names {
            std::fs::write(docs.join(n), b"x").unwrap();
        }
        std::fs::write(dir.join("secret.png"), b"x").unwrap();
        std::fs::write(docs.join("notes.txt"), b"x").unwrap();
        std::os::unix::fs::symlink(dir.join("secret.png"), docs.join("link.png")).unwrap();
        std::os::unix::fs::symlink(docs.join("x.svg"), docs.join("inside.svg")).unwrap();
        for n in names {
            // Through the URL the page asks for, as WebKit hands it over.
            let url = crate::preview::local_url(&docs.join(n));
            let path = crate::preview::local_path(&url).unwrap();
            assert!(servable(&path, &docs).is_some(), "{n}");
        }
        assert_eq!(servable(&docs.join("x.svg"), &docs).unwrap().1, "image/svg+xml");
        assert_eq!(servable(&docs.join("img/z.JPG"), &docs).unwrap().1, "image/jpeg");
        assert!(servable(&docs.join("inside.svg"), &docs).is_some());
        for out in [
            dir.join("secret.png"),
            docs.join("../secret.png"),
            docs.join("img/../../secret.png"),
            docs.join("link.png"),
            docs.join("notes.txt"),
            docs.join("gone.png"),
            docs.join("img"),
        ] {
            assert_eq!(servable(&out, &docs), None, "{}", out.display());
        }
        let _ = std::fs::remove_dir_all(&dir);
    }
}
