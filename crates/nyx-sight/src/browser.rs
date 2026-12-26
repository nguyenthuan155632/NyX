//! Starting a browser of our own and stopping it again.
//!
//! It always runs with a profile folder of its own: a temporary one, removed
//! afterwards, or one the caller names. The person's own browser and profile
//! are never used, and only the process started here is ever stopped.

use std::fs::DirBuilder;
use std::io::pipe;
use std::os::fd::AsRawFd;
use std::os::unix::fs::DirBuilderExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use serde_json::json;

use crate::cdp::Connection;
use crate::error::{Error, Result};
use crate::page::{Page, Viewport};

/// How long the browser may take to give its first answer.
const START: Duration = Duration::from_secs(30);
/// How long it may take to quit by itself before it is killed.
const QUIT: Duration = Duration::from_secs(3);

#[derive(Debug, Clone)]
pub struct LaunchOptions {
    /// The browser to run; by default the first one [`find_browser`] finds.
    pub program: Option<PathBuf>,
    /// A profile folder to use and keep. A temporary one by default.
    pub profile: Option<PathBuf>,
    pub headless: bool,
    /// Device pixels the browser draws for each CSS pixel. A page's own
    /// [`Viewport`] scale changes only what the page is told: frames of a
    /// headless browser are as large as this says.
    pub scale: f64,
    /// More flags for this browser.
    pub flags: Vec<String>,
}

impl Default for LaunchOptions {
    fn default() -> Self {
        LaunchOptions {
            program: None,
            profile: None,
            headless: true,
            scale: 1.0,
            flags: Vec::new(),
        }
    }
}

/// An installed Chromium browser: `$NYX_CHROME`, or one in its usual place.
pub fn find_browser() -> Option<PathBuf> {
    if let Some(given) = std::env::var_os("NYX_CHROME") {
        return Some(PathBuf::from(given)).filter(|p| p.is_file());
    }
    let home = std::env::var_os("HOME").map(PathBuf::from);
    let apps = [Some(PathBuf::from("/")), home];
    let mac = apps.into_iter().flatten().flat_map(|root| {
        [
            "Applications/Google Chrome.app/Contents/MacOS/Google Chrome",
            "Applications/Chromium.app/Contents/MacOS/Chromium",
            "Applications/Microsoft Edge.app/Contents/MacOS/Microsoft Edge",
        ]
        .map(|app| root.join(app))
    });
    let path = std::env::var_os("PATH").unwrap_or_default();
    let named = std::env::split_paths(&path)
        .flat_map(|dir| {
            [
                "google-chrome",
                "google-chrome-stable",
                "chromium",
                "chromium-browser",
            ]
            .map(|name| dir.join(name))
        })
        .collect::<Vec<_>>();
    mac.chain(named).find(|p| p.is_file())
}

/// A profile folder, removed on drop when it is a temporary one.
struct Profile {
    path: PathBuf,
    temporary: bool,
}

impl Profile {
    fn temporary() -> Result<Profile> {
        static NEXT: AtomicU32 = AtomicU32::new(0);
        for _ in 0..100 {
            let path = std::env::temp_dir().join(format!(
                "nyx-sight-{}-{}",
                std::process::id(),
                NEXT.fetch_add(1, Ordering::Relaxed)
            ));
            // Fails if anything is there already, a link included.
            match DirBuilder::new().mode(0o700).create(&path) {
                Ok(()) => {
                    return Ok(Profile {
                        path,
                        temporary: true,
                    });
                }
                Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
                Err(e) => return Err(Error::Launch(format!("{}: {e}", path.display()))),
            }
        }
        Err(Error::Launch("no free name for a profile folder".into()))
    }

    fn given(path: &Path) -> Result<Profile> {
        std::fs::create_dir_all(path)
            .and_then(|()| path.canonicalize())
            .map_err(|e| Error::Launch(format!("{}: {e}", path.display())))
            .and_then(|path| {
                if is_personal(&path) {
                    return Err(Error::Launch(format!(
                        "{} belongs to the person's own browser",
                        path.display()
                    )));
                }
                Ok(Profile {
                    path,
                    temporary: false,
                })
            })
    }
}

/// Whether `path` is in, or contains, the folder where a browser keeps the
/// person's own profiles.
fn is_personal(path: &Path) -> bool {
    let Some(home) = std::env::var_os("HOME").map(PathBuf::from) else {
        return false;
    };
    let home = home.canonicalize().unwrap_or(home);
    [
        "Library/Application Support/Google",
        "Library/Application Support/Chromium",
        "Library/Application Support/Microsoft Edge",
        ".config/google-chrome",
        ".config/chromium",
        ".config/microsoft-edge",
    ]
    .iter()
    .map(|dir| home.join(dir))
    .any(|dir| path.starts_with(&dir) || dir.starts_with(path))
}

impl Drop for Profile {
    fn drop(&mut self) {
        if !self.temporary {
            return;
        }
        // Helper processes may still write for a moment after the browser
        // itself has gone.
        for _ in 0..40 {
            match std::fs::remove_dir_all(&self.path) {
                Ok(()) => return,
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => return,
                Err(_) => std::thread::sleep(Duration::from_millis(50)),
            }
        }
    }
}

/// The started process. Dropping it stops the browser.
struct Process {
    child: Arc<Mutex<Child>>,
}

impl Process {
    fn running(child: &Mutex<Child>) -> bool {
        let mut child = child.lock().unwrap_or_else(|e| e.into_inner());
        matches!(child.try_wait(), Ok(None))
    }

    /// Waits for it to quit by itself; kills it after `grace`.
    fn stop(&self, grace: Duration) {
        let start = Instant::now();
        while start.elapsed() < grace {
            if !Self::running(&self.child) {
                return;
            }
            std::thread::sleep(Duration::from_millis(10));
        }
        let mut child = self.child.lock().unwrap_or_else(|e| e.into_inner());
        // `Child` refuses to signal a process it has already reaped, so this
        // never reaches another one that took over the number.
        let _ = child.kill();
        let _ = child.wait();
    }
}

impl Drop for Process {
    fn drop(&mut self) {
        self.stop(Duration::ZERO);
    }
}

/// A browser started by us. It is stopped when this is dropped.
pub struct Browser {
    connection: Connection,
    // Dropped in this order: first the process, then its profile.
    process: Process,
    profile: Profile,
}

impl Browser {
    pub fn launch(options: &LaunchOptions) -> Result<Browser> {
        let program = match &options.program {
            Some(p) if p.is_file() => p.clone(),
            Some(p) => return Err(Error::NoBrowser(format!("{} is not there", p.display()))),
            None => find_browser().ok_or_else(|| Error::NoBrowser("none is installed".into()))?,
        };
        let profile = match &options.profile {
            Some(path) => Profile::given(path)?,
            None => Profile::temporary()?,
        };
        let failed = |e: std::io::Error| Error::Launch(e.to_string());

        // Both pipes are close-on-exec. The browser gets its ends as
        // descriptors 3 and 4, made in the new process after the fork, so
        // nothing else started from this one receives them.
        let (theirs_in, ours_out) = pipe().map_err(failed)?;
        let (ours_in, theirs_out) = pipe().map_err(failed)?;
        let (fd_in, fd_out) = (theirs_in.as_raw_fd(), theirs_out.as_raw_fd());

        let mut command = Command::new(&program);
        let mut dir = std::ffi::OsString::from("--user-data-dir=");
        dir.push(&profile.path);
        command
            .args(FLAGS)
            .arg(dir)
            .args(options.headless.then_some("--headless=new"))
            .args((options.scale != 1.0).then(|| format!("--force-device-scale-factor={}", options.scale)))
            .args(&options.flags)
            .arg("about:blank")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        // SAFETY: only fcntl and dup2 run between fork and exec, and both
        // are async-signal-safe.
        unsafe {
            command.pre_exec(move || {
                // Moved out of the way first: either may already be 3 or 4.
                let a = libc::fcntl(fd_in, libc::F_DUPFD_CLOEXEC, 10);
                let b = libc::fcntl(fd_out, libc::F_DUPFD_CLOEXEC, 10);
                if a == -1 || b == -1 || libc::dup2(a, 3) == -1 || libc::dup2(b, 4) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = Arc::new(Mutex::new(command.spawn().map_err(failed)?));
        let process = Process {
            child: child.clone(),
        };
        drop((theirs_in, theirs_out));

        let connection = Connection::new(ours_in, ours_out, move || Process::running(&child))?;
        // From here on every early return stops the process and removes the
        // profile.
        connection.call(None, "Browser.getVersion", json!({}), START)?;
        // Nothing lands in the person's Downloads folder.
        connection.call(
            None,
            "Browser.setDownloadBehavior",
            json!({"behavior": "deny"}),
            START,
        )?;
        Ok(Browser {
            connection,
            process,
            profile,
        })
    }

    pub fn connection(&self) -> &Connection {
        &self.connection
    }

    /// Opens a page of its own with the given viewport.
    pub fn new_page(&self, viewport: Viewport) -> Result<Page> {
        self.new_page_with(viewport, None, |_| {})
    }

    /// The same, in the browser context `context` when there is one, which has
    /// cookies and storage of its own (see `Target.createBrowserContext`).
    /// `made` is told the target of the page as soon as there is one, before
    /// anything is done with it: somebody who hears of every new target knows
    /// by that which is this one.
    pub fn new_page_with(
        &self,
        viewport: Viewport,
        context: Option<&str>,
        made: impl FnOnce(&str),
    ) -> Result<Page> {
        Page::open(&self.connection, viewport, context, made)
    }

    /// The process number of the browser.
    pub fn pid(&self) -> u32 {
        let child = &self.process.child;
        child.lock().unwrap_or_else(|e| e.into_inner()).id()
    }

    /// Waits for one that was asked to close, and ends it when it has not
    /// gone after `grace`.
    pub fn stop(&self, grace: Duration) {
        self.process.stop(grace);
    }

    pub fn profile(&self) -> &Path {
        &self.profile.path
    }
}

impl Drop for Browser {
    fn drop(&mut self) {
        let asked = self.connection.send(None, "Browser.close", json!({}));
        self.process
            .stop(if asked.is_ok() { QUIT } else { Duration::ZERO });
    }
}

const FLAGS: [&str; 18] = [
    "--remote-debugging-pipe",
    "--no-first-run",
    "--no-default-browser-check",
    "--disable-extensions",
    "--disable-sync",
    "--disable-background-networking",
    "--disable-component-update",
    "--disable-default-apps",
    "--disable-breakpad",
    "--metrics-recording-only",
    "--mute-audio",
    // The page is watched, not looked at: it must keep drawing.
    "--disable-background-timer-throttling",
    "--disable-backgrounding-occluded-windows",
    "--disable-renderer-backgrounding",
    // No question from the keychain.
    "--use-mock-keychain",
    "--password-store=basic",
    // The same colours on every screen.
    "--force-color-profile=srgb",
    "--disable-features=Translate,MediaRouter",
];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_missing_program_is_an_error() {
        let options = LaunchOptions {
            program: Some("/nowhere/browser".into()),
            ..LaunchOptions::default()
        };
        assert!(matches!(
            Browser::launch(&options),
            Err(Error::NoBrowser(_))
        ));
    }

    /// A program that quits at once is an error, soon, and leaves no profile.
    #[test]
    fn a_program_that_quits_is_an_error() {
        let start = Instant::now();
        let options = LaunchOptions {
            program: Some("/usr/bin/true".into()),
            ..LaunchOptions::default()
        };
        let r = Browser::launch(&options);
        assert!(matches!(r, Err(Error::Closed(_))), "{:?}", r.err());
        assert!(start.elapsed() < Duration::from_secs(10));
    }

    #[test]
    fn temporary_profiles_are_private_and_removed() {
        use std::os::unix::fs::PermissionsExt;
        let a = Profile::temporary().unwrap();
        let b = Profile::temporary().unwrap();
        assert_ne!(a.path, b.path);
        let path = a.path.clone();
        assert_eq!(path.metadata().unwrap().permissions().mode() & 0o777, 0o700);
        std::fs::write(path.join("file"), "x").unwrap();
        drop(a);
        assert!(!path.exists());
        assert!(b.path.exists());
    }

    #[test]
    fn the_persons_own_profile_is_refused() {
        let home = PathBuf::from(std::env::var_os("HOME").unwrap());
        let home = home.canonicalize().unwrap();
        let chrome = home.join("Library/Application Support/Google/Chrome");
        assert!(is_personal(&chrome));
        assert!(is_personal(&chrome.join("Default")));
        assert!(is_personal(&home));
        assert!(!is_personal(&std::env::temp_dir().join("mine")));
    }
}
