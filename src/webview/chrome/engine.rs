//! The one Chrome all Chrome panes share: started at the first use, stopped
//! a while after the last of them closed or when NyX quits, and its profile.
//!
//! The profile is a folder of NyX's own that only the person can open (mode
//! 0700). It is kept, so a login lasts; nothing is ever copied into it. What
//! sites keep there is protected by the folder's mode alone: Chrome is told
//! to leave the Keychain alone.

use std::collections::{HashMap, HashSet};
use std::fs::{DirBuilder, File, OpenOptions, Permissions};
use std::io::ErrorKind;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard, TryLockError};
use std::time::{Duration, Instant};

use nyx_sight::cdp::{Connection, Event, Subscription};
use nyx_sight::{Browser, Error, LaunchOptions, Page, Viewport, find_browser};
use serde::Deserialize;
use serde_json::{Value, json};

use super::context::Context;
use super::tab::Msg;

/// How long Chrome runs on after its last pane closed: opening the next one
/// is quick then.
const LINGERS: Duration = Duration::from_secs(60);
/// How long Chrome may take for one of the calls that set it up.
const SETUP: Duration = Duration::from_secs(15);
/// How long a Chrome of ours that ends may take before another one starts.
const ENDS: Duration = Duration::from_secs(10);
/// How long NyX waits for its Chrome when it quits, also for one that starts
/// just now.
const QUITS: Duration = Duration::from_secs(3);
/// How long a NyX that starts waits for one that quits just now to let go of
/// the profile.
const LETS_GO: Duration = Duration::from_secs(4);
/// What of that is left for the tabs once Chrome is gone.
const TABS: Duration = Duration::from_millis(500);
/// How long after a page said that it opens a window there may be one.
const OPENS: Duration = Duration::from_secs(3);
/// An address no program is for (see `Running::hands_nothing_on`).
const NOWHERE: &str = "nyx-nowhere:";
/// Device pixels for a pixel of a page: what a Retina screen has. A headless
/// Chrome draws no finer than it was started for, and for another screen the
/// picture is made smaller.
pub const SCALE: f64 = 2.0;

/// What a page may not have at all: nothing here could show what it would
/// ask, or hold it to one answer.
const BLINK: &str = "--disable-blink-features=WebBluetooth,WebUSB,WebHID,Serial,FileSystemAccess,FileSystemAccessLocal";
/// Should a page ever get at a camera or a microphone, it is one Chrome makes
/// up, not one of this Mac.
const NO_DEVICES: &str = "--use-fake-device-for-media-stream";
/// The names CDP has for what pages ask to use. Each is denied, for all sites, in
/// the profile and in each context (see `denies`).
const PERMISSIONS: [&str; 17] = [
    "camera",
    "microphone",
    "geolocation",
    "notifications",
    "midi",
    "display-capture",
    "clipboard-read",
    "clipboard-write",
    "idle-detection",
    "local-fonts",
    "nfc",
    "background-sync",
    "background-fetch",
    "persistent-storage",
    "window-management",
    "screen-wake-lock",
    "storage-access",
];

pub(super) fn lock<T>(m: &Mutex<T>) -> MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|e| e.into_inner())
}

/// Why there is no page of Chrome's to be had, as the person and the agent are
/// told.
pub const NOT_INSTALLED: &str = "Chrome is not installed: install Google Chrome, or use a WebKit page (nyx web open --webkit URL)";
pub const IN_USE: &str = "another NyX uses the Chrome profile: close its Chrome pages, or use a WebKit page (nyx web open --webkit URL)";
/// What both end with.
const ELSEWHERE: &str = ", or use a WebKit page (nyx web open --webkit URL)";

/// `why` as a session is told: a page elsewhere is not what it asked for.
pub fn without_elsewhere(why: String) -> String {
    why.strip_suffix(ELSEWHERE).map(String::from).unwrap_or(why)
}

const QUITTING: &str = "NyX is quitting";

/// The folder of the shared Chrome, held by this process alone while its file
/// `lock` is locked.
struct Held {
    _lock: File,
}

impl Held {
    fn take(dir: &Path) -> Result<Held, String> {
        private_folder(dir)?;
        let says = |e: std::io::Error| format!("the Chrome profile cannot be used: {e}");
        let file = OpenOptions::new().create(true).append(true).mode(0o600).open(dir.join("lock")).map_err(says)?;
        // SAFETY: flock on a descriptor that is open.
        if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
            let e = std::io::Error::last_os_error();
            return Err(if e.kind() == ErrorKind::WouldBlock { IN_USE.into() } else { says(e) });
        }
        Ok(Held { _lock: file })
    }

    /// The same, waiting for a NyX that has it `most` that long: one that quit
    /// has its Chrome end first.
    /// `over`: this NyX quits by now.
    fn wait(dir: &Path, most: Duration, over: &AtomicBool) -> Result<Held, String> {
        let by = Instant::now() + most;
        loop {
            match Held::take(dir) {
                Err(why) if why == IN_USE && over.load(Ordering::SeqCst) => return Err(QUITTING.into()),
                Err(why) if why == IN_USE && Instant::now() < by => std::thread::sleep(Duration::from_millis(50)),
                taken => return taken,
            }
        }
    }
}

/// Makes `dir` if need be, and sees to it that it is a folder nobody else can
/// look into.
fn private_folder(dir: &Path) -> Result<(), String> {
    let says = |e: std::io::Error| format!("the Chrome profile cannot be used: {}: {e}", dir.display());
    if let Some(parent) = dir.parent() {
        std::fs::create_dir_all(parent).map_err(says)?;
    }
    match DirBuilder::new().mode(0o700).create(dir) {
        Err(e) if e.kind() != ErrorKind::AlreadyExists => return Err(says(e)),
        _ => {}
    }
    let there = dir.symlink_metadata().map_err(says)?;
    if !there.is_dir() {
        return Err(format!("the Chrome profile cannot be used: {} is not a folder", dir.display()));
    }
    std::fs::set_permissions(dir, Permissions::from_mode(0o700)).map_err(says)
}

/// A Chrome that runs. It is stopped when the last holder lets go.
pub struct Running {
    // Stopped first, while the folder is still held.
    browser: Browser,
    _events: [Subscription; 2],
    windows: Windows,
    /// An empty page of NyX's own (see `hands_nothing_on`).
    own: Page,
    /// Where Chrome writes what is downloaded, until it is known where to.
    pub downloads: PathBuf,
    /// Those under way, by Chrome's name for them and for their file.
    under_way: UnderWay,
    /// The contexts there are beside the profile.
    contexts: Mutex<HashSet<String>>,
    _held: Held,
}

type UnderWay = Arc<Mutex<HashSet<String>>>;

/// Whose each page of Chrome is: a pane's, or a window that a page opened.
#[derive(Clone, Default)]
pub struct Windows(Arc<Mutex<Tabs>>);

#[derive(Default)]
struct Tabs {
    by_target: HashMap<String, Sender<Msg>>,
    /// How many pages are being made for panes. One that is not known yet may
    /// be one of those.
    making: usize,
    /// Such pages, standing still until that is known, and when each came.
    held: Vec<(New, Instant)>,
    /// Where the page of a target said last that it opens a window to.
    opens: HashMap<String, (String, Instant)>,
    /// The page that said so last: some windows do not say whose they are.
    opened: Option<String>,
}

/// Something that runs in Chrome from now on, standing still.
#[derive(Clone)]
struct New {
    session: String,
    target: String,
    page: bool,
    openers: Vec<String>,
}

/// What is to be done about it.
#[derive(Debug, PartialEq)]
enum Step {
    Go(String),
    Close(String),
}

impl Tabs {
    fn came(&mut self, new: New, now: Instant) -> Option<Step> {
        if !new.page || self.by_target.contains_key(&new.target) {
            return Some(Step::Go(new.session));
        }
        if new.openers.is_empty() && self.making > 0 {
            self.held.push((new, now));
            return None;
        }
        let late = |t: &Tabs, of: &String| t.opens.get(of).is_none_or(|(_, at)| now.saturating_duration_since(*at) > OPENS);
        let last = self.opened.clone().filter(|of| new.openers.is_empty() && !late(self, of));
        let opener = new.openers.iter().chain(&last).find(|of| self.by_target.contains_key(*of)).cloned();
        let Some(opener) = opener else {
            // Nobody holds it to anything: it is not to be.
            return Some(Step::Close(new.target));
        };
        // What it said before was blocked, or has its window.
        let url = if late(self, &opener) { None } else { self.opens.remove(&opener).map(|(url, _)| url) };
        let window = Msg::Window { of: opener.clone(), target: new.target.clone(), session: new.session, url: url.unwrap_or_default() };
        let sent = self.by_target.get(&opener).is_some_and(|tab| tab.send(window).is_ok());
        (!sent).then_some(Step::Close(new.target))
    }

    /// A page that was being made is there, or came to nothing.
    fn made(&mut self, page: Option<(&str, Sender<Msg>)>) -> Vec<Step> {
        self.making = self.making.saturating_sub(1);
        if let Some((target, tab)) = page {
            self.by_target.insert(target.to_string(), tab);
        }
        let held = std::mem::take(&mut self.held);
        held.into_iter().filter_map(|(new, came)| self.came(new, came)).collect()
    }
}

impl Windows {
    /// The page of `target` says that it opens a window to `url`. Told as it
    /// is heard, before the window itself is.
    pub fn opens(&self, target: &str, url: String) {
        let mut tabs = lock(&self.0);
        tabs.opens.insert(target.to_string(), (url, Instant::now()));
        tabs.opened = Some(target.to_string());
    }

    fn gone(&self, target: &str) {
        let mut tabs = lock(&self.0);
        tabs.by_target.remove(target);
        tabs.opens.remove(target);
    }
}

fn does(connection: &nyx_sight::cdp::Connection, step: Step) {
    let _ = match step {
        Step::Go(session) => connection.send(Some(&session), "Runtime.runIfWaitingForDebugger", json!({})),
        Step::Close(target) => connection.send(None, "Target.closeTarget", json!({"targetId": target})),
    };
}

/// What Chrome tells of something new, if it stands still.
fn new(event: &Event) -> Option<New> {
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Info {
        target_id: String,
        r#type: String,
        opener_id: Option<String>,
        opener_frame_id: Option<String>,
    }
    #[derive(Deserialize)]
    #[serde(rename_all = "camelCase")]
    struct Attached {
        session_id: String,
        target_info: Info,
        waiting_for_debugger: bool,
    }
    let Attached { session_id, target_info: info, waiting_for_debugger } = event.params().ok()?;
    let openers = [info.opener_id, info.opener_frame_id].into_iter().flatten().collect();
    waiting_for_debugger.then_some(New { session: session_id, target: info.target_id, page: info.r#type == "page", openers })
}

impl Running {
    /// Has Chrome end, and waits for that until `by`: then it is ended.
    ///
    /// It does not go while it loads a file down, so that is broken off first
    /// and no other begins. One that began just now may be told of only after
    /// that.
    fn ends(&self, by: Instant) {
        let connection = self.connection();
        let contexts: Vec<Option<String>> = std::iter::once(None).chain(lock(&self.contexts).iter().cloned().map(Some)).collect();
        for context in &contexts {
            let _ = connection.send(None, "Browser.setDownloadBehavior", within(context.as_deref(), json!({"behavior": "deny"})));
        }
        let mut broken = HashSet::new();
        let mut asked = false;
        while !connection.is_closed() && Instant::now() < by {
            let new: Vec<String> = lock(&self.under_way).difference(&broken).cloned().collect();
            // Whose each is was not told: the others have none of that name.
            for (guid, context) in new.iter().flat_map(|guid| contexts.iter().map(move |c| (guid, c))) {
                self.cancels(guid, context.as_deref());
            }
            // It writes what it still has to when asked to close.
            if !asked || !new.is_empty() {
                let _ = connection.send(None, "Browser.close", json!({}));
                asked = true;
            }
            broken.extend(new);
            std::thread::sleep(Duration::from_millis(10));
        }
        self.browser.stop(by.saturating_duration_since(Instant::now()));
        // What came of one that was not all there is nobody's.
        for guid in lock(&self.under_way).drain() {
            let _ = std::fs::remove_file(self.downloads.join(guid));
        }
    }

    fn start(dir: &Path, program: Option<PathBuf>, over: &AtomicBool) -> Result<Running, String> {
        if find_browser().is_none() {
            return Err(NOT_INSTALLED.into());
        }
        let held = Held::wait(dir, LETS_GO, over)?;
        let downloads = dir.join("downloads");
        // Left by a NyX that was ended: nobody waits for them any more.
        let _ = std::fs::remove_dir_all(&downloads);
        private_folder(&downloads)?;
        let profile = dir.join("profile");
        private_folder(&profile)?;
        let options = LaunchOptions {
            program,
            profile: Some(profile),
            scale: SCALE,
            flags: vec![BLINK.into(), "--disable-component-extensions-with-background-pages".into(), "--deny-permission-prompts".into(), NO_DEVICES.into()],
            ..LaunchOptions::default()
        };
        let browser = Browser::launch(&options).map_err(|e| match e {
            Error::NoBrowser(_) => NOT_INSTALLED.to_string(),
            e => format!("Chrome did not start: {e}"),
        })?;
        let failed = |e: Error| format!("Chrome did not start: {e}");
        let connection = browser.connection().clone();
        let own = browser.new_page(Viewport { width: 100, height: 100, scale: 1.0 }).map_err(failed)?;
        let windows = Windows::default();
        // The thread ends when the browser does, which drops the sender. It is
        // decided at once whose a window is, in the order things are told, and
        // done there.
        let (tx, rx) = mpsc::channel::<Step>();
        let theirs = windows.clone();
        let events = connection.watch(None, &["Target.attachedToTarget"], move |event| {
            let step = new(&event).and_then(|new| lock(&theirs.0).came(new, event.received));
            let _ = step.map(|step| tx.send(step));
        });
        {
            let connection = connection.clone();
            let run = move || rx.into_iter().for_each(|step| does(&connection, step));
            std::thread::Builder::new().name("nyx-chrome".into()).spawn(run).map_err(|e| failed(Error::Launch(e.to_string())))?;
        }
        let under_way = UnderWay::default();
        let known = under_way.clone();
        let loads = connection.watch(None, &["Browser.downloadWillBegin", "Browser.downloadProgress"], move |event| {
            let Some(p) = event.params::<Value>().ok() else { return };
            let Some(guid) = p["guid"].as_str().filter(|g| !g.is_empty() && g.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) else { return };
            if matches!(p["state"].as_str(), None | Some("inProgress")) { lock(&known).insert(guid.into()) } else { lock(&known).remove(guid) };
        });
        denies(&connection, &downloads, None).map_err(failed)?;
        connection.call(None, "Target.setDiscoverTargets", json!({"discover": true}), SETUP).map_err(failed)?;
        // A window a page opens stands still until it is known whose it is.
        let attach = json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true});
        connection.call(None, "Target.setAutoAttach", attach, SETUP).map_err(failed)?;
        // Waited for: from the start on nothing is handed to another program.
        let _ = own.call("Page.navigate", json!({"url": NOWHERE}));
        Ok(Running { browser, _events: [events, loads], windows, own, downloads, under_way, contexts: Mutex::default(), _held: held })
    }

    pub fn connection(&self) -> &nyx_sight::cdp::Connection {
        self.browser.connection()
    }

    #[cfg(test)]
    pub fn pid(&self) -> u32 {
        self.browser.pid()
    }

    /// Who is told of the windows pages open.
    pub fn windows(&self) -> &Windows {
        &self.windows
    }

    /// To be called for each click and key, with it and once it is done.
    ///
    /// Chrome hands an address such as `mailto:` to the program for it, for
    /// any page and frame and without a question, but only one after each
    /// click or key. None of its settings ends that, and it is not a request
    /// that could be stopped. So that one is used up here at once, with an
    /// address no program is for.
    pub fn hands_nothing_on(&self) {
        let _ = self.own.send("Page.navigate", json!({"url": NOWHERE}));
    }

    /// Breaks off the download that Chrome calls `guid`, of a page in `context`.
    pub fn cancels(&self, guid: &str, context: Option<&str>) {
        let _ = self.connection().send(None, "Browser.cancelDownload", within(context, json!({"guid": guid})));
    }

    /// One more part of Chrome with cookies and logins of its own, in memory
    /// only, held to what the profile is held to.
    fn context(&self) -> nyx_sight::Result<String> {
        let made = self.connection().call(None, "Target.createBrowserContext", json!({}), SETUP)?;
        let id = made["browserContextId"].as_str().ok_or_else(|| Error::Bad("no browserContextId".into()))?.to_string();
        if let Err(e) = denies(self.connection(), &self.downloads, Some(&id)) {
            self.drops_context(&id);
            return Err(e);
        }
        lock(&self.contexts).insert(id.clone());
        Ok(id)
    }

    /// Everything in it goes, and the pages that are still open there.
    pub fn drops_context(&self, id: &str) {
        lock(&self.contexts).remove(id);
        let _ = self.connection().send(None, "Target.disposeBrowserContext", json!({"browserContextId": id}));
    }

    /// A page for a pane, in `context` or the profile, whose windows are told to
    /// `tab`.
    fn page(&self, viewport: Viewport, context: Option<&str>, tab: Sender<Msg>) -> nyx_sight::Result<Page> {
        lock(&self.windows.0).making += 1;
        let ends = |page: Option<(&str, Sender<Msg>)>| {
            let steps = lock(&self.windows.0).made(page);
            steps.into_iter().for_each(|step| does(self.connection(), step));
        };
        let mut made = None;
        let page = self.browser.new_page_with(viewport, context, |target| {
            made = Some(target.to_string());
            ends(Some((target, tab)));
        });
        if page.is_err() {
            match made {
                Some(target) => {
                    self.windows.gone(&target);
                    does(self.connection(), Step::Close(target));
                }
                None => ends(None),
            }
        }
        page
    }
}

/// `params` of a call that is about `context`, or about the profile.
fn within(context: Option<&str>, mut params: Value) -> Value {
    if let Some(context) = context {
        params["browserContextId"] = context.into();
    }
    params
}

/// Denies the pages of `context` what they may ask to use, and has Chrome keep
/// what they download in `downloads`. Chrome does this for one context at a
/// time: what the profile is told holds in no other. What it is started with
/// (`BLINK` and the like) holds in all.
fn denies(connection: &nyx_sight::cdp::Connection, downloads: &Path, context: Option<&str>) -> nyx_sight::Result<()> {
    for name in PERMISSIONS {
        // A Chrome that does not know one has no such thing to deny.
        connection.send(None, "Browser.setPermission", within(context, json!({"permission": {"name": name}, "setting": "denied"})))?;
    }
    // Waited for, and so are those: they are done in turn.
    let kept = json!({"behavior": "allowAndName", "downloadPath": downloads, "eventsEnabled": true});
    connection.call(None, "Browser.setDownloadBehavior", within(context, kept), SETUP).map(drop)
}

/// A page of the shared Chrome. Chrome runs for as long as there is one.
pub struct Opened {
    pub page: Page,
    pub running: Arc<Running>,
    /// Chrome's name for the context it is in, if that is not the profile.
    pub context: Option<String>,
    engine: Engine,
}

impl Drop for Opened {
    fn drop(&mut self) {
        let target = self.page.target().to_string();
        self.running.windows.gone(&target);
        let _ = self.running.connection().send(None, "Target.closeTarget", json!({"targetId": target}));
        self.engine.left();
    }
}

#[derive(Default)]
struct State {
    running: Option<Arc<Running>>,
    /// And contexts: what is in one is not to go while somebody holds it.
    pages: usize,
    /// Counts the pages opened so far: tells whether one came meanwhile.
    opened: u64,
}

/// A Chrome of ours that ends: it is gone once this is dropped.
struct Ending {
    running: Option<Arc<Running>>,
    ending: Arc<AtomicUsize>,
}

impl Drop for Ending {
    fn drop(&mut self) {
        self.running = None;
        self.ending.fetch_sub(1, Ordering::SeqCst);
    }
}

/// The shared Chrome of the profile in one folder. Clones are the same.
#[derive(Clone)]
pub struct Engine {
    dir: PathBuf,
    state: Arc<Mutex<State>>,
    /// NyX quits: none is started any more.
    over: Arc<AtomicBool>,
    /// How many of ours end just now. They still have the profile.
    ending: Arc<AtomicUsize>,
    /// Why Chrome made no context the last time, if it is why, and which Chrome
    /// that was: it says nothing of the next one.
    no_contexts: Arc<Mutex<Option<(Connection, String)>>>,
    made: Instant,
    /// Started in the place of the Chrome that is installed.
    #[cfg(test)]
    pub program: Option<PathBuf>,
}

impl Engine {
    pub fn new(dir: PathBuf) -> Engine {
        Engine {
            dir,
            state: Arc::default(),
            over: Arc::default(),
            ending: Arc::default(),
            no_contexts: Arc::default(),
            made: Instant::now(),
            #[cfg(test)]
            program: None,
        }
    }

    /// Opens an empty page in `context`, or in the profile when there is none,
    /// whose windows are told to `tab`. Starts Chrome if it does not run, which
    /// takes a second or so.
    pub fn open(&self, viewport: Viewport, context: Option<&Context>, tab: Sender<Msg>) -> Result<Opened, String> {
        let running = self.enters().map_err(|why| if context.is_some() { without_elsewhere(why) } else { why })?;
        // Never in the profile when it was to be apart from that.
        let made = context.map(|context| context.id(&running, self)).transpose();
        let opened = made.and_then(|context| {
            let page = running.page(viewport, context.as_deref(), tab).map_err(|e| format!("Chrome opened no page: {e}"))?;
            Ok((page, context))
        });
        match opened {
            Ok((page, context)) => Ok(Opened { page, running, context, engine: self.clone() }),
            Err(why) => {
                self.left();
                Err(why)
            }
        }
    }

    /// The Chrome that runs, started if need be, for one more page.
    fn enters(&self) -> Result<Arc<Running>, String> {
        let mut state = self.unless_ending();
        if self.over.load(Ordering::SeqCst) {
            return Err(QUITTING.into());
        }
        if state.running.as_ref().is_some_and(|r| r.connection().is_closed()) {
            state.running = None;
        }
        let running = match &state.running {
            Some(running) => running.clone(),
            None => {
                let started = Arc::new(Running::start(&self.dir, self.program(), &self.over)?);
                // It stops again here.
                if self.over.load(Ordering::SeqCst) {
                    return Err(QUITTING.into());
                }
                state.running = Some(started.clone());
                started
            }
        };
        state.pages += 1;
        state.opened += 1;
        Ok(running)
    }

    /// A context in `running`, which counts as a page of it until `left`.
    pub(super) fn makes_context(&self, running: &Running) -> Result<String, String> {
        let made = running.context();
        // Not when Chrome went meanwhile: that says nothing of the next one.
        *lock(&self.no_contexts) = match &made {
            Err(e @ (Error::Protocol { .. } | Error::Bad(_))) => Some((running.connection().clone(), format!("this Chrome keeps no page apart from the others: {e}"))),
            _ => None,
        };
        let id = made.map_err(|e| format!("Chrome keeps no page apart from the others: {e}"))?;
        lock(&self.state).pages += 1;
        Ok(id)
    }

    /// Whether pages can be kept apart, or why not. It is taken for so until
    /// Chrome says otherwise, and again once that Chrome is gone.
    pub fn keeps_apart(&self) -> Result<(), String> {
        match &*lock(&self.no_contexts) {
            Some((chrome, why)) if !chrome.is_closed() => Err(why.clone()),
            _ => Ok(()),
        }
    }

    /// Closes a page nobody is there for.
    pub fn closes(&self, target: &str) {
        if let Some(running) = &lock(&self.state).running {
            does(running.connection(), Step::Close(target.into()));
        }
    }

    /// The state, once no Chrome of ours is about to end any more: one that
    /// does has the profile until it is gone.
    fn unless_ending(&self) -> MutexGuard<'_, State> {
        let by = Instant::now() + ENDS;
        loop {
            let state = lock(&self.state);
            if self.ending.load(Ordering::SeqCst) == 0 || Instant::now() >= by {
                return state;
            }
            drop(state);
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Takes the Chrome that runs, to end it. To be called with the state held.
    fn takes(&self, state: &mut State) -> Option<Ending> {
        let running = state.running.take()?;
        self.ending.fetch_add(1, Ordering::SeqCst);
        Some(Ending { running: Some(running), ending: self.ending.clone() })
    }

    fn program(&self) -> Option<PathBuf> {
        #[cfg(test)]
        return self.program.clone();
        #[cfg(not(test))]
        None
    }

    /// A page or a context is gone: with the last one Chrome goes too, after a
    /// while.
    pub(super) fn left(&self) {
        let mut state = lock(&self.state);
        state.pages = state.pages.saturating_sub(1);
        if state.pages > 0 || state.running.is_none() {
            return;
        }
        let (engine, opened) = (self.clone(), state.opened);
        drop(state);
        let ends = move || {
            std::thread::sleep(LINGERS);
            let mut state = lock(&engine.state);
            let over = if state.pages == 0 && state.opened == opened { engine.takes(&mut state) } else { None };
            drop(state);
            drop(over);
        };
        let _ = std::thread::Builder::new().name("nyx-chrome-end".into()).spawn(ends);
    }

    /// Stops Chrome, whatever is open in it, and waits until it is gone.
    pub fn stop(&self) {
        self.stop_by(Instant::now() + QUITS);
    }

    fn stop_by(&self, by: Instant) {
        let ending = self.takes(&mut lock(&self.state));
        let Some(ending) = ending else { return };
        let Some(running) = &ending.running else { return };
        running.ends(by.checked_sub(TABS).unwrap_or(by));
        // The tabs let go of theirs once they hear of the end, and have put a
        // file that was all there where it goes.
        while Arc::strong_count(running) > 1 && Instant::now() < by {
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Whether a page can be opened, or why not: Chrome is there, and no other
    /// NyX has the profile.
    pub fn ready(&self) -> Result<(), String> {
        // One that starts now holds the state for a while: it says for itself.
        // One that ends lets go of the profile soon.
        let runs = self.state.try_lock().map_or(true, |s| s.running.is_some());
        if runs || self.ending.load(Ordering::SeqCst) > 0 {
            return Ok(());
        }
        if find_browser().is_none() {
            return Err(NOT_INSTALLED.into());
        }
        match Held::take(&self.dir) {
            // Perhaps the NyX before this one, which quits: the start waits for
            // it, and says so when it stays.
            Err(why) if why == IN_USE && self.made.elapsed() < LETS_GO => Ok(()),
            taken => taken.map(drop),
        }
    }

    /// NyX quits. One that starts just now is not waited for to its end: it
    /// stops by itself once NyX, or what starts it, is through.
    pub fn quit(&self) {
        self.over.store(true, Ordering::SeqCst);
        let by = Instant::now() + QUITS;
        while matches!(self.state.try_lock(), Err(TryLockError::WouldBlock)) {
            if Instant::now() >= by {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        self.stop_by(by);
    }

    /// Stops Chrome and removes the profile: every login, cookie and setting
    /// in it.
    pub fn delete_profile(&self) -> Result<(), String> {
        self.stop();
        drop(self.unless_ending());
        // Not while another NyX uses it.
        let held = Held::take(&self.dir)?;
        let mut result = Ok(());
        for name in ["profile", "downloads"] {
            // Helpers of Chrome may write a moment longer.
            for _ in 0..40 {
                result = match std::fs::remove_dir_all(self.dir.join(name)) {
                    Err(e) if e.kind() != ErrorKind::NotFound => Err(format!("the Chrome profile was not removed: {e}")),
                    _ => Ok(()),
                };
                if result.is_ok() {
                    break;
                }
                std::thread::sleep(Duration::from_millis(50));
            }
            result.clone()?;
        }
        drop(held);
        result
    }

    /// Whether there is a profile to delete.
    pub fn has_profile(&self) -> bool {
        self.dir.join("profile").is_dir()
    }

    #[cfg(test)]
    pub fn connection(&self) -> Option<nyx_sight::cdp::Connection> {
        lock(&self.state).running.as_ref().map(|r| r.connection().clone())
    }

    #[cfg(test)]
    pub fn pid(&self) -> Option<u32> {
        lock(&self.state).running.as_ref().map(|r| r.pid())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A folder of a test's own, gone at its end.
    struct Folder(PathBuf);

    impl Folder {
        fn new(name: &str) -> Folder {
            let dir = std::env::temp_dir().join(format!("nyx-chrome-{name}-{}", std::process::id()));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Folder(dir)
        }
    }

    impl Drop for Folder {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn the_profile_is_the_persons_alone_and_one_nyxs_at_a_time() {
        let folder = Folder::new("held");
        let dir = folder.0.join("chrome");
        std::fs::create_dir(&dir).unwrap();
        std::fs::set_permissions(&dir, Permissions::from_mode(0o755)).unwrap();
        let held = Held::take(&dir).unwrap();
        assert_eq!(dir.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        assert_eq!(Held::take(&dir).err().as_deref(), Some(IN_USE));
        drop(held);
        assert!(Held::take(&dir).is_ok());
        // Not one that leads elsewhere.
        let link = folder.0.join("link");
        std::os::unix::fs::symlink(&dir, &link).unwrap();
        assert!(Held::take(&link).is_err());
    }

    #[test]
    fn what_one_chrome_cannot_do_says_nothing_of_the_next() {
        let engine = Engine::new(PathBuf::from("nowhere"));
        let ((_theirs, writer), (reader, chrome)) = (std::io::pipe().unwrap(), std::io::pipe().unwrap());
        let connection = Connection::new(reader, writer, || true).unwrap();
        *lock(&engine.no_contexts) = Some((connection.clone(), "it cannot".into()));
        assert_eq!(engine.keeps_apart(), Err("it cannot".into()));
        // It ends.
        drop(chrome);
        let by = Instant::now() + Duration::from_secs(5);
        while !connection.is_closed() && Instant::now() < by {
            std::thread::sleep(Duration::from_millis(5));
        }
        assert_eq!(engine.keeps_apart(), Ok(()));
    }

    #[test]
    fn a_session_is_sent_to_no_page_elsewhere() {
        assert_eq!(without_elsewhere(NOT_INSTALLED.into()), "Chrome is not installed: install Google Chrome");
        assert_eq!(without_elsewhere(IN_USE.into()), "another NyX uses the Chrome profile: close its Chrome pages");
        assert_eq!(without_elsewhere(QUITTING.into()), QUITTING);
    }

    fn page(target: &str, openers: &[&str]) -> New {
        New { session: format!("session of {target}"), target: target.into(), page: true, openers: openers.iter().map(|o| o.to_string()).collect() }
    }

    #[test]
    fn a_page_is_a_panes_or_a_window_or_is_closed() {
        let now = Instant::now();
        let windows = Windows::default();
        let ((one, told_one), (two, _told_two)) = (mpsc::channel(), mpsc::channel());
        let window = |told: &mpsc::Receiver<Msg>| match told.try_recv() {
            Ok(Msg::Window { of, target, url, .. }) => Some((of, target, url)),
            _ => None,
        };
        let some = |of: &str, target: &str, url: &str| Some((of.to_string(), target.to_string(), url.to_string()));
        lock(&windows.0).making = 1;
        assert!(lock(&windows.0).made(Some(("one", one))).is_empty());
        // Its popup was blocked; then a pane is made, whose page is told of
        // before it is known.
        windows.opens("one", "/blocked".into());
        lock(&windows.0).making = 2;
        assert_eq!(lock(&windows.0).came(page("two", &[]), now), None);
        // Meanwhile it opens one, which says whose it is, and one that does not.
        windows.opens("one", "/first".into());
        assert_eq!(lock(&windows.0).came(page("first", &["one"]), now), None);
        assert_eq!(window(&told_one), some("one", "first", "/first"));
        windows.opens("one", "/second".into());
        assert_eq!(lock(&windows.0).came(page("second", &[]), now), None);
        // The pane has its page: another is still being made.
        assert_eq!(lock(&windows.0).made(Some(("two", two))), [Step::Go("session of two".into())]);
        assert!(window(&told_one).is_none());
        // That one comes to nothing: what is left is a window.
        assert!(lock(&windows.0).made(None).is_empty());
        assert_eq!(window(&told_one), some("one", "second", "/second"));
        // However long that took: what counts is when the window came.
        let long_ago = now.checked_sub(OPENS * 2).unwrap();
        lock(&windows.0).making = 1;
        windows.opens("one", "/held".into());
        lock(&windows.0).opens.get_mut("one").unwrap().1 = long_ago;
        assert_eq!(lock(&windows.0).came(page("held", &[]), long_ago), None);
        assert!(lock(&windows.0).made(None).is_empty());
        assert_eq!(window(&told_one), some("one", "held", "/held"));
        // Nobody's, a window of a window, and one of a pane that is gone.
        assert_eq!(lock(&windows.0).came(page("odd", &[]), now + OPENS * 2), Some(Step::Close("odd".into())));
        assert_eq!(lock(&windows.0).came(page("third", &["second"]), now), Some(Step::Close("third".into())));
        windows.opens("one", "/late".into());
        windows.gone("one");
        assert_eq!(lock(&windows.0).came(page("late", &["one"]), now), Some(Step::Close("late".into())));
        assert_eq!(lock(&windows.0).came(page("late", &[]), now), Some(Step::Close("late".into())));
        // All else goes on.
        assert_eq!(lock(&windows.0).came(New { page: false, ..page("worker", &[]) }, now), Some(Step::Go("session of worker".into())));
    }

    #[test]
    fn nyx_quits_though_chrome_is_just_starting() {
        let folder = Folder::new("quits");
        let engine = Engine::new(folder.0.join("chrome"));
        let starts = lock(&engine.state);
        let other = engine.clone();
        let since = Instant::now();
        std::thread::spawn(move || other.quit()).join().unwrap();
        assert!(since.elapsed() < QUITS + Duration::from_secs(1));
        drop(starts);
        let (tx, _rx) = mpsc::channel();
        assert_eq!(engine.open(Viewport::default(), None, tx).err().as_deref(), Some(QUITTING));
    }

    #[test]
    fn nyx_quits_though_another_has_the_profile() {
        if find_browser().is_none() {
            return;
        }
        let folder = Folder::new("quits-held");
        let engine = Engine::new(folder.0.join("chrome"));
        let _other = Held::take(&engine.dir).unwrap();
        let opens = engine.clone();
        let opens = std::thread::spawn(move || opens.open(Viewport::default(), None, mpsc::channel().0).err());
        std::thread::sleep(Duration::from_millis(300));
        let since = Instant::now();
        engine.quit();
        assert!(since.elapsed() < Duration::from_secs(1), "{:?}", since.elapsed());
        assert_eq!(opens.join().unwrap().as_deref(), Some(QUITTING));
    }

    #[test]
    fn a_chrome_of_ours_that_ends_is_waited_for() {
        let folder = Folder::new("ends");
        let engine = Engine::new(folder.0.join("chrome"));
        engine.ending.fetch_add(1, Ordering::SeqCst);
        let held = Held::take(&engine.dir).unwrap();
        assert_eq!(engine.ready(), Ok(()), "it is no other NyX");
        let ending = Ending { running: None, ending: engine.ending.clone() };
        let ends = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(200));
            drop((held, ending));
        });
        let since = Instant::now();
        drop(engine.unless_ending());
        assert!(since.elapsed() >= Duration::from_millis(150));
        ends.join().unwrap();
        assert!(Held::take(&engine.dir).is_ok());
    }

    #[test]
    fn a_nyx_that_starts_waits_for_the_one_that_quits() {
        let folder = Folder::new("again");
        let dir = folder.0.join("chrome");
        let before = Held::take(&dir).unwrap();
        let mut engine = Engine::new(dir.clone());
        if find_browser().is_some() {
            assert_eq!(engine.ready(), Ok(()));
            engine.made = Instant::now().checked_sub(LETS_GO).unwrap();
            assert_eq!(engine.ready(), Err(IN_USE.into()));
        }
        let quits = std::thread::spawn(move || {
            std::thread::sleep(Duration::from_millis(300));
            drop(before);
        });
        let held = Held::wait(&dir, LETS_GO, &AtomicBool::new(false)).unwrap();
        quits.join().unwrap();
        // One that stays is told of.
        assert_eq!(Held::wait(&dir, Duration::from_millis(120), &AtomicBool::new(false)).err().as_deref(), Some(IN_USE));
        drop(held);
    }

    #[test]
    fn a_deleted_profile_is_gone_and_another_nyxs_is_left_alone() {
        let folder = Folder::new("delete");
        let engine = Engine::new(folder.0.join("chrome"));
        engine.delete_profile().unwrap();
        assert!(!engine.has_profile());
        std::fs::create_dir_all(folder.0.join("chrome/profile/Default")).unwrap();
        let other = Held::take(&folder.0.join("chrome")).unwrap();
        assert_eq!(engine.delete_profile(), Err(IN_USE.into()));
        assert!(engine.has_profile());
        drop(other);
        engine.delete_profile().unwrap();
        assert!(!engine.has_profile());
    }
}
