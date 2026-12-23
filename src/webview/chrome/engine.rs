//! The one Chrome all Chrome panes share: started at the first use, stopped
//! a while after the last of them closed or when NyX quits, and its profile.
//!
//! The profile is a folder of NyX's own that only the person can open (mode
//! 0700). It is kept, so a login lasts; nothing is ever copied into it. What
//! sites keep there is protected by the folder's mode alone: Chrome is told
//! to leave the Keychain alone.

use std::collections::HashMap;
use std::fs::{DirBuilder, File, OpenOptions, Permissions};
use std::io::ErrorKind;
use std::os::fd::AsRawFd;
use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;

use nyx_sight::cdp::{Event, Subscription};
use nyx_sight::{Browser, Error, LaunchOptions, Page, Viewport, find_browser};
use serde::Deserialize;
use serde_json::json;

use super::tab::Msg;

/// How long Chrome runs on after its last pane closed: opening the next one
/// is quick then.
const LINGERS: Duration = Duration::from_secs(60);
/// How long Chrome may take for one of the calls that set it up.
const SETUP: Duration = Duration::from_secs(15);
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
/// The names CDP has for what pages ask to use. Each is denied, for all sites.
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
    _events: Subscription,
    tabs: Arc<Mutex<Tabs>>,
    /// Where Chrome writes what is downloaded, until it is known where to.
    pub downloads: PathBuf,
    _held: Held,
}

/// Who hears of the windows pages open.
#[derive(Default)]
struct Tabs {
    by_target: HashMap<String, Sender<Msg>>,
    /// The page that opened a window last: some windows do not say whose they
    /// are.
    opened: Option<String>,
}

impl Running {
    fn start(dir: &Path) -> Result<Running, String> {
        if find_browser().is_none() {
            return Err(NOT_INSTALLED.into());
        }
        let held = Held::take(dir)?;
        let downloads = dir.join("downloads");
        // Left by a NyX that was ended: nobody waits for them any more.
        let _ = std::fs::remove_dir_all(&downloads);
        private_folder(&downloads)?;
        let profile = dir.join("profile");
        private_folder(&profile)?;
        let options = LaunchOptions {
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
        let tabs: Arc<Mutex<Tabs>> = Arc::default();
        // The thread ends when the browser does, which drops the sender.
        let (tx, rx) = mpsc::channel::<Event>();
        let events = connection.watch(None, &["Target.attachedToTarget"], move |event| drop(tx.send(event)));
        {
            let (connection, tabs) = (connection.clone(), tabs.clone());
            let run = move || {
                for event in rx {
                    attached(&connection, &tabs, &event);
                }
            };
            std::thread::Builder::new().name("nyx-chrome".into()).spawn(run).map_err(|e| failed(Error::Launch(e.to_string())))?;
        }
        for name in PERMISSIONS {
            // A Chrome that does not know one has no such thing to deny.
            let _ = connection.call(None, "Browser.setPermission", json!({"permission": {"name": name}, "setting": "denied"}), SETUP);
        }
        let kept = json!({"behavior": "allowAndName", "downloadPath": downloads, "eventsEnabled": true});
        connection.call(None, "Browser.setDownloadBehavior", kept, SETUP).map_err(failed)?;
        connection.call(None, "Target.setDiscoverTargets", json!({"discover": true}), SETUP).map_err(failed)?;
        // A window a page opens stands still until it is known whose it is.
        let attach = json!({"autoAttach": true, "waitForDebuggerOnStart": true, "flatten": true});
        connection.call(None, "Target.setAutoAttach", attach, SETUP).map_err(failed)?;
        Ok(Running { browser, _events: events, tabs, downloads, _held: held })
    }

    pub fn connection(&self) -> &nyx_sight::cdp::Connection {
        self.browser.connection()
    }

    #[cfg(test)]
    pub fn pid(&self) -> u32 {
        self.browser.pid()
    }

    /// The page of `target` opens a window next.
    pub fn opens(&self, target: &str) {
        lock(&self.tabs).opened = Some(target.to_string());
    }
}

/// Something new runs in Chrome: a window a page opened goes to that page's
/// tab, still standing; all else goes on.
fn attached(connection: &nyx_sight::cdp::Connection, tabs: &Mutex<Tabs>, event: &Event) {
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
    let Ok(Attached { session_id, target_info: info, waiting_for_debugger }) = event.params::<Attached>() else {
        return;
    };
    let tabs = lock(tabs);
    let opened = info.r#type == "page" && !tabs.by_target.contains_key(&info.target_id);
    let opener = info.opener_id.or(info.opener_frame_id).or_else(|| tabs.opened.clone());
    if opened && let Some(tab) = opener.and_then(|opener| tabs.by_target.get(&opener)) {
        let _ = tab.send(Msg::Window { target: info.target_id, session: session_id });
        return;
    }
    drop(tabs);
    if waiting_for_debugger {
        let _ = connection.send(Some(&session_id), "Runtime.runIfWaitingForDebugger", json!({}));
    }
}

/// A page of the shared Chrome. Chrome runs for as long as there is one.
pub struct Opened {
    pub page: Page,
    pub running: Arc<Running>,
    engine: Engine,
}

impl Drop for Opened {
    fn drop(&mut self) {
        let target = self.page.target().to_string();
        lock(&self.running.tabs).by_target.remove(&target);
        let _ = self.running.connection().send(None, "Target.closeTarget", json!({"targetId": target}));
        self.engine.left();
    }
}

#[derive(Default)]
struct State {
    running: Option<Arc<Running>>,
    pages: usize,
    /// Counts the pages opened so far: tells whether one came meanwhile.
    opened: u64,
    /// NyX quits: none is started any more.
    over: bool,
}

/// The shared Chrome of the profile in one folder. Clones are the same.
#[derive(Clone)]
pub struct Engine {
    dir: PathBuf,
    state: Arc<Mutex<State>>,
}

impl Engine {
    pub fn new(dir: PathBuf) -> Engine {
        Engine { dir, state: Arc::default() }
    }

    /// Opens an empty page, whose windows are told to `tab`. Starts Chrome if
    /// it does not run, which takes a second or so.
    pub fn open(&self, viewport: Viewport, tab: Sender<Msg>) -> Result<Opened, String> {
        let mut state = lock(&self.state);
        if state.over {
            return Err("NyX is quitting".into());
        }
        if state.running.as_ref().is_some_and(|r| r.connection().is_closed()) {
            state.running = None;
        }
        let running = match &state.running {
            Some(running) => running.clone(),
            None => {
                let started = Arc::new(Running::start(&self.dir)?);
                state.running = Some(started.clone());
                started
            }
        };
        state.pages += 1;
        state.opened += 1;
        drop(state);
        match running.browser.new_page(viewport) {
            Ok(page) => {
                lock(&running.tabs).by_target.insert(page.target().to_string(), tab);
                Ok(Opened { page, running, engine: self.clone() })
            }
            Err(e) => {
                self.left();
                Err(format!("Chrome opened no page: {e}"))
            }
        }
    }

    /// A page is gone: with the last one Chrome goes too, after a while.
    fn left(&self) {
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
            let over = if state.pages == 0 && state.opened == opened { state.running.take() } else { None };
            drop(state);
            drop(over);
        };
        let _ = std::thread::Builder::new().name("nyx-chrome-end".into()).spawn(ends);
    }

    /// Stops Chrome, whatever is open in it, and waits until it is gone.
    pub fn stop(&self) {
        let running = lock(&self.state).running.take();
        let Some(running) = running else { return };
        // It writes what it still has to when asked to close.
        let _ = running.connection().send(None, "Browser.close", json!({}));
        for _ in 0..300 {
            if running.connection().is_closed() {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        // The tabs let go of theirs once they hear of the end.
        for _ in 0..200 {
            if Arc::strong_count(&running) == 1 {
                break;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    }

    /// Whether a page can be opened, or why not: Chrome is there, and no other
    /// NyX has the profile.
    pub fn ready(&self) -> Result<(), String> {
        // One that starts now holds the state for a while: it says for itself.
        let runs = self.state.try_lock().map_or(true, |s| s.running.is_some());
        if runs {
            return Ok(());
        }
        if find_browser().is_none() {
            return Err(NOT_INSTALLED.into());
        }
        Held::take(&self.dir).map(drop)
    }

    /// NyX quits.
    pub fn quit(&self) {
        lock(&self.state).over = true;
        self.stop();
    }

    /// Stops Chrome and removes the profile: every login, cookie and setting
    /// in it.
    pub fn delete_profile(&self) -> Result<(), String> {
        self.stop();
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
