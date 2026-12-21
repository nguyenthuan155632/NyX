//! GitHub for the Git panel: whether `gh` can reach the repository's
//! GitHub (checked once per repository, and again only after it failed),
//! who is signed in, the repository's settings, and what every screen
//! shares: "Needs your attention" and each branch's pull request.
//!
//! Everything is read on the worker, on lanes of its own, so a slow GitHub
//! never holds up the status or a diff. The store reads again when the
//! panel opens, on `r`, after the panel's own GitHub actions, and every
//! few minutes while the panel shows in a focused window; never while it
//! is hidden. A read that failed is not retried by itself: only by those.

use std::cell::{Cell, RefCell};
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

use nyx_git::Error;
use nyx_git::github::{Attention, Bound, BranchPr, Cached, GitHub, PrState, RepoInfo, Watch, find_branch_pr};

use super::shared::epoch;
use super::touch::{self, Patch};
use super::worker::{Done, Job};

/// The lane of the sign-in check and of what the store reads.
pub const LANE: &str = "github";
/// The lane of the Pull requests list and its counts.
pub const LIST_LANE: &str = "github-list";
/// The lane of the filter chips' counts.
pub const COUNTS_LANE: &str = "github-counts";
/// The lane of a pull request's detail, files and diff.
pub const PULL_LANE: &str = "github-pull";
/// The lane of a pull request's whole diff, for its review: read beside
/// the detail and the files, not after them.
pub const DIFF_LANE: &str = "github-diff";
/// The lane of what was kept on disk: read beside GitHub, never behind it.
pub const CACHE_LANE: &str = "github-cache";
/// The lane of a pull request's files: read beside its detail, not after.
pub const FILES_LANE: &str = "github-files";
/// The lane of what changes GitHub or the checkout: merge, comment,
/// reply, resolve, checkout. One at a time.
pub const WRITE_LANE: &str = "github-write";

/// How often the store reads again while the panel shows.
pub const EVERY: Duration = Duration::from_secs(180);

/// The pull requests' details kept on disk, per repository: the last 50
/// opened.
pub const DETAIL_GROUP: &str = "pr-";
pub const DETAIL_BOUND: Bound = Bound::month(50, 8 << 20);
/// Their files (the viewed marks with them), as last read.
pub const FILES_GROUP: &str = "files-";
pub const FILES_BOUND: Bound = Bound::month(50, 2 << 20);
/// Their diffs, by head: a diff at one head never changes. Fewer, and none
/// too big to read back at once.
pub const DIFF_GROUP: &str = "diff-";
pub const DIFF_BOUND: Bound = Bound::month(20, 4 << 20);

/// How GitHub can be reached from this repository.
#[derive(Clone, Debug, Default, PartialEq)]
pub enum Access {
    /// Not checked yet.
    #[default]
    Unknown,
    /// Being checked.
    Checking,
    /// Signed in, and the repository is on GitHub.
    Ready,
    /// No remote of the repository is on GitHub.
    NotGitHub,
    /// The `gh` program is not installed.
    GhMissing,
    /// `gh` has no account for the host, or its token is refused.
    NotSignedIn(String),
    /// GitHub could not be reached.
    Offline(String),
    /// Something else went wrong.
    Failed(String),
}

impl Access {
    /// What an error of a GitHub read says about access, if anything:
    /// offline, signed out, gh gone.
    pub fn of(e: &Error) -> Option<Access> {
        match e {
            Error::GhMissing => Some(Access::GhMissing),
            Error::NotSignedIn(m) | Error::Auth(m) => Some(Access::NotSignedIn(m.clone())),
            Error::Offline(m) => Some(Access::Offline(m.clone())),
            Error::TimedOut => Some(Access::Offline(e.to_string())),
            _ => None,
        }
    }
}

/// The cache file of what the screens share (`GitHub::save_value`).
const WATCH_KEY: &str = "watch";

/// The answer of the first step of the check, which reads nothing from
/// GitHub: the repository's handle, the account this session already
/// checked for it, and what the screens share as it was last read.
pub struct Located {
    gh: GitHub,
    known: Option<(String, Option<RepoInfo>)>,
    kept: Option<Cached<Watch>>,
}

/// The answer of the sign-in check.
pub struct Checked {
    gh: GitHub,
    /// Who is signed in, or why that is not known (offline, signed out).
    login: Result<String, Error>,
    info: Option<RepoInfo>,
    /// What the screens share, read beside the check.
    watched: Option<Result<Watch, Error>>,
}

/// The repositories whose sign-in was checked in this process: the handle
/// (its host, owner, name, gh and working tree), the login and the
/// settings. Another window, or the panel coming back to the repository,
/// starts from them instead of asking gh again; a read that finds the
/// account signed out drops its entry.
static KNOWN: Mutex<Vec<(GitHub, String, Option<RepoInfo>)>> = Mutex::new(Vec::new());

fn known(gh: &GitHub) -> Option<(String, Option<RepoInfo>)> {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).iter().find(|(g, _, _)| g == gh).map(|(_, login, info)| (login.clone(), info.clone()))
}

fn remember(gh: &GitHub, login: &str, info: Option<RepoInfo>) {
    let mut k = KNOWN.lock().unwrap_or_else(|e| e.into_inner());
    k.retain(|(g, _, _)| g != gh);
    if k.len() >= 64 {
        k.remove(0);
    }
    k.push((gh.clone(), login.to_string(), info));
}

fn unknown(gh: &GitHub) {
    KNOWN.lock().unwrap_or_else(|e| e.into_inner()).retain(|(g, _, _)| g != gh);
}

/// Read what the screens share, and keep it on disk for the next start.
fn watch(gh: &GitHub, cache: Option<&Path>) -> Result<Watch, Error> {
    let w = gh.watch()?;
    if let Some(dir) = cache {
        // A cache that cannot be written only loses the next quick start.
        let _ = gh.save_value(dir, WATCH_KEY, &Cached { value: w.clone(), fetched_at: epoch(SystemTime::now()) });
    }
    Ok(w)
}

/// Where the check is.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Step {
    #[default]
    Idle,
    /// The handle is being found.
    Locating,
    /// Found, not known to this session: the check is next.
    Located,
    /// gh is asked.
    Checking,
}

/// GitHub as the panel's screens see it (`Ctx::github`).
pub struct Store {
    pub access: Access,
    handle: Option<GitHub>,
    /// The signed-in account's login.
    pub login: Option<String>,
    pub info: Option<RepoInfo>,
    /// "Needs your attention"; `None` until read.
    pub attention: Option<Vec<Attention>>,
    /// The pull request of each branch (open first, then the latest).
    pub branch_prs: Vec<BranchPr>,
    /// When `attention` and `branch_prs` were read.
    pub fetched: Option<SystemTime>,
    /// `attention` and `branch_prs` are the ones kept on disk, shown while
    /// GitHub is read.
    pub kept: bool,
    /// The last read failed with this (offline, rate limited): what was
    /// read before is kept.
    pub error: Option<Error>,
    /// Bumped at each read the store starts: screens showing GitHub data
    /// read theirs again when it moves.
    pub round: u64,
    /// Where lists are cached for offline use.
    cache: Option<PathBuf>,
    /// Where what the panel reads of the repository itself (its status,
    /// branches, log) is kept, for every repository, on GitHub or not.
    local: Option<PathBuf>,
    /// A read was asked for (`refresh`), not started yet.
    wanted: Cell<bool>,
    /// A read is out.
    reading: bool,
    /// The step of the sign-in check.
    step: Step,
    /// When the next periodic read is due while the panel shows: a while
    /// after the last read finished.
    next: Option<Instant>,
    /// Never reads (a test's panel, until it says how to reach GitHub).
    idle: bool,
    /// When to read again after a write of the panel (`touch::RECHECKS`):
    /// GitHub's search has it only after a moment.
    again: Vec<Instant>,
    /// What writes of the panel changed on pull requests, by number, and
    /// until when it is laid over what is read (`None` until `settle`).
    patches: RefCell<Vec<(u32, Patch, Option<Instant>)>>,
}

impl Default for Store {
    fn default() -> Self {
        Store::new(dirs::data_dir().map(|d| d.join("Nyx/github")))
    }
}

impl Store {
    pub fn new(cache: Option<PathBuf>) -> Store {
        Store {
            access: Access::Unknown,
            handle: None,
            login: None,
            info: None,
            attention: None,
            branch_prs: Vec::new(),
            fetched: None,
            kept: false,
            error: None,
            round: 0,
            local: cache.as_ref().map(|c| c.join("local")),
            cache,
            wanted: Cell::new(false),
            reading: false,
            step: Step::Idle,
            next: None,
            idle: false,
            again: Vec::new(),
            patches: RefCell::new(Vec::new()),
        }
    }

    /// A store that reads nothing (the panels of tests).
    #[cfg(test)]
    pub fn idle() -> Store {
        Store { idle: true, ..Store::new(None) }
    }

    /// A store that reads nothing, keeping the repository's own reads
    /// under `cache` (tests).
    #[cfg(test)]
    pub fn idle_with(cache: PathBuf) -> Store {
        Store { idle: true, ..Store::new(Some(cache)) }
    }

    /// The handle for jobs to clone, once signed in.
    pub fn handle(&self) -> Option<&GitHub> {
        self.handle.as_ref().filter(|_| self.access == Access::Ready)
    }

    /// The handle while GitHub cannot be reached, for what was cached of
    /// it (its lists): reads with it fall back on the cache.
    pub fn offline_handle(&self) -> Option<&GitHub> {
        self.handle.as_ref().filter(|_| matches!(self.access, Access::Ready | Access::Offline(_)))
    }

    /// The handle as soon as it is found, before the sign-in is known: for
    /// what was kept on disk, never to ask GitHub.
    pub fn located(&self) -> Option<&GitHub> {
        self.handle.as_ref().filter(|_| !matches!(self.access, Access::NotGitHub | Access::GhMissing))
    }

    /// The folder lists are cached in.
    pub fn cache(&self) -> Option<&Path> {
        self.cache.as_deref()
    }

    /// The folder the repository's own reads are kept in
    /// (`nyx_git::github::LocalRepo`).
    pub fn local(&self) -> Option<&Path> {
        self.local.as_deref()
    }

    /// The folder and the handle what was kept of GitHub is read and
    /// written with: as soon as the handle is found.
    pub fn kept(&self) -> Option<(GitHub, PathBuf)> {
        Some((self.located()?.clone(), self.cache.clone()?))
    }

    /// `owner/name`, once known.
    pub fn name_with_owner(&self) -> Option<String> {
        self.handle.as_ref().map(GitHub::name_with_owner)
    }

    /// The pull request of `branch`, as its number and state: the open one,
    /// else the latest. For the Branches list and the Overview's branch
    /// card; `None` until read, or when the branch has none.
    pub fn branch_pr(&self, branch: &str) -> Option<(u32, PrState)> {
        self.branch_pull_request(branch).map(|p| (p.number, p.state))
    }

    /// The whole row of `branch_pr`, with its URL.
    pub fn branch_pull_request(&self, branch: &str) -> Option<&BranchPr> {
        find_branch_pr(&self.branch_prs, branch)
    }

    /// Read again at the next chance (`r`, after an action, the panel
    /// opened). A failed sign-in check is made again too.
    pub fn refresh(&self) {
        self.wanted.set(true);
    }

    /// A write of the panel changed pull request `n` so: "Needs your
    /// attention" and the branch chips show it from the next `settle`,
    /// and every read that comes in `touch::WINDOW` gets it laid over.
    pub fn patch(&self, n: u32, p: Patch) {
        self.patches.borrow_mut().push((n, p, None));
    }

    /// The write that made `p` on pull request `n` failed: it is laid no
    /// more.
    pub fn unpatch(&self, n: u32, p: &Patch) {
        self.patches.borrow_mut().retain(|q| !(q.0 == n && q.1 == *p));
    }

    /// Lay the patches asked for over what is shown, and drop those whose
    /// time is over (`now`).
    pub fn settle(&mut self, now: Instant) {
        let mut patches = self.patches.borrow_mut();
        for p in patches.iter_mut() {
            p.2.get_or_insert(now + touch::WINDOW);
        }
        patches.retain(|p| p.2.is_some_and(|t| t > now));
        let mut attention = self.attention.take();
        for (n, p, _) in patches.iter() {
            if let Some(rows) = attention.as_mut() {
                for a in rows.iter_mut().filter(|a| a.pr.number == *n) {
                    p.row(&mut a.pr);
                }
                rows.retain(|a| {
                    a.pr.number != *n
                        || match p {
                            // Reviewed: no longer asked for; the other reasons stand.
                            Patch::Reviewed { .. } => a.reason != nyx_git::github::AttentionReason::ReviewRequested,
                            Patch::State(s) => s.is_open(),
                            _ => true,
                        }
                });
            }
            if let Patch::State(s) = p {
                for b in self.branch_prs.iter_mut().filter(|b| b.number == *n) {
                    b.state = *s;
                }
            }
        }
        self.attention = attention;
    }

    /// A write of the panel answered (`now`): read again now (`refresh`)
    /// and a little later, twice.
    pub fn recheck(&mut self, now: Instant) {
        self.again = touch::RECHECKS.iter().map(|d| now + *d).collect();
    }

    /// Read again if what is shown was read longer than `age` ago (the
    /// window back to the front).
    pub fn refresh_if_older(&self, age: Duration) {
        if self.access == Access::Ready && self.fetched.is_none_or(|f| !f.elapsed().is_ok_and(|e| e <= age)) {
            self.refresh();
        }
    }

    /// A read was asked for and not started yet (tests).
    #[cfg(test)]
    pub fn wanted(&self) -> bool {
        self.wanted.get()
    }

    /// When the reads after a write are due (tests).
    #[cfg(test)]
    pub fn rechecks(&self) -> &[Instant] {
        &self.again
    }

    /// A read is asked for or out.
    #[cfg(test)]
    pub fn busy(&self) -> bool {
        self.reading || self.step != Step::Idle
    }

    /// Signed in with `gh` as the handle, as the check would leave it
    /// (tests).
    #[cfg(test)]
    pub fn set_ready(&mut self, gh: GitHub, login: &str) {
        self.handle = Some(gh);
        self.login = Some(login.into());
        self.access = Access::Ready;
        self.idle = false;
    }

    /// Found as `gh`, gh still asked who is signed in, as the check leaves
    /// it between its steps (tests).
    #[cfg(test)]
    pub fn set_located(&mut self, gh: GitHub) {
        self.handle = Some(gh);
        self.access = Access::Checking;
        self.step = Step::Checking;
        self.idle = false;
    }

    /// The jobs to start now: the sign-in check when it was never made (or
    /// failed and a read is asked), else a read when one is asked.
    pub fn jobs(&mut self) -> Vec<Job> {
        if self.idle {
            return Vec::new();
        }
        let asked = self.wanted.get();
        let checked = matches!(self.access, Access::Ready | Access::NotGitHub);
        if self.step == Step::Located
            && let Some(gh) = self.handle.clone()
        {
            // Not known to this session: gh is asked who is signed in and,
            // beside it, what the screens share, so a signed-in start
            // waits for one round trip, not three in a row.
            self.step = Step::Checking;
            let cache = self.cache.clone();
            return vec![Job::new(LANE, "gh-access", move |_| {
                let (check, watched) = std::thread::scope(|s| {
                    let watched = s.spawn(|| watch(&gh, cache.as_deref()));
                    (gh.check(), watched.join().unwrap_or_else(|_| Err(Error::Other("Reading GitHub failed unexpectedly".into()))))
                });
                // The handle is kept when the check fails: offline, the
                // cached lists of the repository still show. The settings
                // are a nicety (merge methods, the viewer's name): the
                // panel works without them.
                let (login, info) = match check {
                    Ok((login, info)) => (Ok(login), info),
                    Err(e) => (Err(e), None),
                };
                Ok(Checked { gh, login, info, watched: Some(watched) })
            })];
        }
        if self.step != Step::Idle || self.reading {
            return Vec::new();
        }
        if !checked {
            if self.access != Access::Unknown && !asked {
                return Vec::new();
            }
            self.wanted.set(false);
            self.access = Access::Checking;
            self.step = Step::Locating;
            self.round += 1;
            let cache = self.cache.clone();
            // Local only (git config, files): answers at once.
            let job = Job::on_repo(LANE, "gh-locate", move |repo| {
                let gh = GitHub::for_repo(repo)?;
                let kept = cache.as_deref().and_then(|dir| gh.load_value::<Watch>(dir, WATCH_KEY));
                Ok(Located { known: known(&gh), kept, gh })
            });
            return vec![job];
        }
        // Never read: read now. A read that failed is not retried on its
        // own (offline, rate limited, a timeout would start gh again and
        // again): only when asked (`r`, Retry, the section or the panel
        // opened) or when the next periodic read is due (`due`).
        let first = self.attention.is_none() && self.error.is_none();
        let Some(gh) = self.handle().cloned().filter(|_| asked || first) else {
            return Vec::new();
        };
        self.wanted.set(false);
        self.reading = true;
        self.round += 1;
        let cache = self.cache.clone();
        vec![Job::new(LANE, "gh-watch", move |_| watch(&gh, cache.as_deref())).coalesced()]
    }

    /// What the screens share came, read at `now`.
    fn watched(&mut self, w: Watch, now: Instant) {
        self.attention = Some(w.attention);
        self.branch_prs = w.branches;
        self.fetched = Some(SystemTime::now());
        self.kept = false;
        self.error = None;
        // The next periodic read is a whole while after this one.
        self.next = Some(now + EVERY);
        // What the panel just wrote, before GitHub's search has it.
        self.settle(now);
    }

    /// A read of what the screens share failed.
    fn watch_failed(&mut self, e: Error) {
        // Signed out since: the check is made again on the next read.
        if let Some(Access::NotSignedIn(m)) = Access::of(&e) {
            if let Some(gh) = &self.handle {
                unknown(gh);
            }
            self.access = Access::NotSignedIn(m);
        }
        self.error = Some(e);
    }

    /// The answer of one of the store's jobs, come at `now`; false when
    /// `d` is not one.
    pub fn done(&mut self, d: Done, now: Instant) -> bool {
        match d.tag {
            "gh-locate" => {
                self.step = Step::Idle;
                match d.take::<Located>() {
                    Ok(Located { gh, known, kept }) => {
                        // Last known, shown until GitHub answers.
                        if let Some(k) = kept
                            && self.attention.is_none()
                        {
                            self.attention = Some(k.value.attention);
                            self.branch_prs = k.value.branches;
                            self.fetched = u64::try_from(k.fetched_at).ok().map(|s| UNIX_EPOCH + Duration::from_secs(s));
                            self.kept = true;
                        }
                        self.handle = Some(gh);
                        match known {
                            Some((login, info)) => {
                                self.login = Some(login);
                                self.info = info;
                                self.access = Access::Ready;
                                self.error = None;
                                // What the screens share is read right after.
                                self.wanted.set(true);
                            }
                            None => self.step = Step::Located,
                        }
                    }
                    Err(Error::NotFound(_)) => self.access = Access::NotGitHub,
                    Err(e) => self.access = Access::of(&e).unwrap_or_else(|| Access::Failed(e.to_string())),
                }
                true
            }
            "gh-access" => {
                self.step = Step::Idle;
                match d.take::<Checked>() {
                    Ok(Checked { gh, login: Ok(login), info, watched }) => {
                        remember(&gh, &login, info.clone());
                        self.handle = Some(gh);
                        self.login = Some(login);
                        self.info = info;
                        self.access = Access::Ready;
                        self.error = None;
                        match watched {
                            Some(Ok(w)) => self.watched(w, now),
                            // Read again as a read of its own, which says
                            // why when it fails.
                            _ => self.wanted.set(true),
                        }
                    }
                    Ok(Checked { gh, login: Err(e), .. }) => {
                        unknown(&gh);
                        self.handle = Some(gh);
                        self.access = Access::of(&e).unwrap_or_else(|| Access::Failed(e.to_string()));
                    }
                    Err(Error::NotFound(_)) => self.access = Access::NotGitHub,
                    Err(e) => self.access = Access::of(&e).unwrap_or_else(|| Access::Failed(e.to_string())),
                }
                true
            }
            "gh-watch" => {
                self.reading = false;
                // The next periodic read is a whole while after this one
                // finished, however long it took or whoever asked for it.
                self.next = Some(now + EVERY);
                match d.take::<Watch>() {
                    Ok(w) => self.watched(w, now),
                    Err(e) => self.watch_failed(e),
                }
                true
            }
            _ => false,
        }
    }

    /// The panel follows another repository: nothing of this one is kept.
    pub fn forget(&mut self) {
        let cache = self.cache.take();
        *self = Store::new(cache);
    }

    /// Every few minutes while the panel shows in a focused window
    /// (`live`), a read is asked, at most once per [`EVERY`] counted from
    /// when the last read finished; when the next one is due. Nothing is
    /// asked, and no deadline given, while it is not live or while a read
    /// is out (its answer sets the next deadline).
    pub fn due(&mut self, now: Instant, live: bool) -> Option<Instant> {
        if !live || self.access != Access::Ready || self.reading {
            return None;
        }
        let at = *self.next.get_or_insert(now + EVERY);
        if at <= now {
            self.refresh();
            self.next = Some(now + EVERY);
        }
        // The reads after a write: one at a time, the next after the
        // answer of this one.
        if self.again.first().is_some_and(|&t| t <= now) {
            self.again.retain(|&t| t > now);
            self.refresh();
        }
        match (self.next, self.again.first().copied()) {
            (Some(a), Some(b)) => Some(a.min(b)),
            (a, b) => a.or(b),
        }
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use crate::gitpanel::worker::{Stamp, To};

    /// A fixture of nyx-git's GitHub tests.
    pub fn fixture(name: &str) -> String {
        std::fs::read_to_string(format!("{}/crates/nyx-git/tests/fixtures/github/{name}", env!("CARGO_MANIFEST_DIR"))).unwrap()
    }

    /// A folder removed when dropped.
    pub struct Temp(pub PathBuf);

    impl Temp {
        pub fn new(what: &str) -> Temp {
            use std::sync::atomic::{AtomicU32, Ordering};
            static N: AtomicU32 = AtomicU32::new(0);
            let dir = std::env::temp_dir().join(format!("nyx-gh-{what}-{}-{}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
            let _ = std::fs::remove_dir_all(&dir);
            std::fs::create_dir_all(&dir).unwrap();
            Temp(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    /// A gh that prints fixture `name` whatever it is asked, and keeps its
    /// arguments; no network.
    pub fn fake_gh(t: &Temp, name: &str) -> PathBuf {
        let body = if name.is_empty() { String::new() } else { fixture(name) };
        std::fs::write(t.0.join("response"), body).unwrap();
        let script = format!("#!/bin/sh\nprintf '%s\\n' \"$@\" >> '{d}/args'\ncat > /dev/null\ncat '{d}/response'\n", d = t.0.display());
        let path = t.0.join("gh");
        std::fs::write(&path, script).unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755)).unwrap();
        path
    }

    /// A handle on nyx-term/nyx that runs `program`.
    pub fn handle(program: PathBuf) -> GitHub {
        let mut gh = GitHub::new("github.com", "nyx-term", "nyx").unwrap();
        gh.set_program(Some(program));
        gh
    }

    /// What a fake gh answering fixture `name` makes of it through `read`,
    /// read once per test run: every gh started is a fork, and forks
    /// race other tests writing the scripts they run.
    pub fn parsed<T: Clone + Send + Sync + 'static>(name: &str, read: impl FnOnce(&GitHub) -> T) -> T {
        use std::any::Any;
        use std::collections::HashMap;
        use std::sync::{Mutex, OnceLock};
        static SEEN: OnceLock<Mutex<HashMap<String, Box<dyn Any + Send + Sync>>>> = OnceLock::new();
        let mut seen = SEEN.get_or_init(Mutex::default).lock().unwrap_or_else(|e| e.into_inner());
        if let Some(v) = seen.get(name).and_then(|v| v.downcast_ref::<T>()) {
            return v.clone();
        }
        let t = Temp::new("parsed");
        let v = read(&handle(fake_gh(&t, name)));
        seen.insert(name.to_string(), Box::new(v.clone()));
        v
    }

    /// The sign-in check's answer for `gh`.
    pub fn checked(gh: GitHub, login: Result<String, Error>) -> Checked {
        Checked { gh, login, info: None, watched: None }
    }

    /// An answer to `tag`, as the worker gives it.
    pub fn answer<T: std::any::Any + Send>(to: To, lane: &'static str, tag: &'static str, v: Result<T, Error>) -> Done {
        Done {
            to,
            lane,
            tag,
            coalesce: false,
            changes: false,
            stamp: Stamp { generation: 0, seq: 0 },
            result: v.map(|v| Box::new(v) as crate::gitpanel::worker::Payload),
        }
    }

    fn tags(jobs: &[Job]) -> Vec<&'static str> {
        jobs.iter().map(|j| j.tag).collect()
    }

    /// A handle of its own for a test: the session's checks are shared by
    /// every store of the process.
    fn own_handle(owner: &str) -> GitHub {
        let mut gh = GitHub::new("github.com", owner, "nyx").unwrap();
        gh.set_program(None);
        gh
    }

    #[test]
    fn checks_once_and_again_only_after_a_failure() {
        let mut st = Store::new(None);
        let now = Instant::now();
        assert_eq!(tags(&st.jobs()), ["gh-locate"]);
        assert_eq!(st.access, Access::Checking);
        // Nothing more while it runs, asked or not.
        st.refresh();
        assert!(st.jobs().is_empty());
        let gh = own_handle("check-once");
        st.done(answer(To::Panel, LANE, "gh-locate", Ok(Located { gh: gh.clone(), known: None, kept: None })), now);
        assert_eq!(st.access, Access::Checking);
        assert_eq!(st.located(), Some(&gh), "found before gh answers");
        assert_eq!(tags(&st.jobs()), ["gh-access"]);
        assert!(st.jobs().is_empty() && st.busy());
        st.done(answer::<Checked>(To::Panel, LANE, "gh-access", Err(Error::NotSignedIn("github.com".into()))), now);
        assert_eq!(st.access, Access::NotSignedIn("github.com".into()));
        // A failed check is made again only when a read is asked.
        st.wanted.set(false);
        assert!(st.jobs().is_empty());
        st.refresh();
        assert_eq!(tags(&st.jobs()), ["gh-locate"]);
        st.done(answer::<Located>(To::Panel, LANE, "gh-locate", Err(Error::NotFound("no GitHub remote".into()))), now);
        assert_eq!(st.access, Access::NotGitHub);
        // Not on GitHub: never checked again, nothing read.
        st.refresh();
        assert!(st.jobs().is_empty() && !st.busy());
    }

    /// What the screens share shows from disk at once; the check and the
    /// first read come in one answer; a repository checked once in this
    /// session is ready without asking gh again, and reads in the
    /// background.
    #[test]
    fn last_known_first_then_one_round_trip_then_none() {
        let now = Instant::now();
        let gh = own_handle("known-once");
        let branches = parsed("watch.json", |gh| gh.watch().unwrap()).branches;
        let attention = parsed("watch.json", |gh| gh.watch().unwrap()).attention;
        let mut old = Watch { attention: attention.clone(), branches: branches.clone() };
        old.attention.truncate(1);
        let mut st = Store::new(None);
        st.jobs();
        st.done(answer(To::Panel, LANE, "gh-locate", Ok(Located { gh: gh.clone(), known: None, kept: Some(Cached { value: old, fetched_at: 1_000 }) })), now);
        assert_eq!(st.attention.as_ref().map(Vec::len), Some(1), "the kept rows show while gh is asked");
        assert!(st.kept && st.access == Access::Checking);
        assert_eq!(st.fetched, Some(UNIX_EPOCH + Duration::from_secs(1_000)));
        assert_eq!(st.branch_pr("feat/history-palette"), Some((418, PrState::Open)));
        assert_eq!(tags(&st.jobs()), ["gh-access"]);
        let fresh = Watch { attention: attention.clone(), branches: branches.clone() };
        let checked = Checked { gh: gh.clone(), login: Ok("you-dev".into()), info: None, watched: Some(Ok(fresh)) };
        st.done(answer(To::Panel, LANE, "gh-access", Ok(checked)), now);
        assert_eq!((st.access.clone(), st.login.as_deref()), (Access::Ready, Some("you-dev")));
        assert_eq!(st.attention.as_ref().map(Vec::len), Some(3));
        assert!(!st.kept && !st.busy());
        assert!(st.jobs().is_empty(), "read with the check: no second read");
        assert_eq!(st.due(now, true), Some(now + EVERY));

        // Another window, or the panel back on the repository.
        assert_eq!(known(&gh), Some(("you-dev".to_string(), None)));
        let mut again = Store::new(None);
        again.jobs();
        again.done(answer(To::Panel, LANE, "gh-locate", Ok(Located { gh: gh.clone(), known: known(&gh), kept: None })), now);
        assert_eq!(again.access, Access::Ready, "no gh asked");
        assert_eq!(tags(&again.jobs()), ["gh-watch"], "refreshed in the background");
        // Signed out since: forgotten for the session.
        again.done(answer::<Watch>(To::Panel, LANE, "gh-watch", Err(Error::NotSignedIn("github.com".into()))), now);
        assert!(matches!(again.access, Access::NotSignedIn(_)));
        assert_eq!(known(&gh), None);
    }

    /// The check's own read failed: a read of its own follows, which says
    /// why.
    #[test]
    fn a_check_without_its_read_reads_after() {
        let now = Instant::now();
        let gh = own_handle("read-after");
        let mut st = Store::new(None);
        st.jobs();
        st.done(answer(To::Panel, LANE, "gh-locate", Ok(Located { gh: gh.clone(), known: None, kept: None })), now);
        st.jobs();
        let checked = Checked { gh, login: Ok("you-dev".into()), info: None, watched: Some(Err(Error::RateLimited("slow down".into()))) };
        st.done(answer(To::Panel, LANE, "gh-access", Ok(checked)), now);
        assert_eq!(st.access, Access::Ready);
        assert_eq!(tags(&st.jobs()), ["gh-watch"]);
    }

    #[test]
    fn errors_say_how_github_is_reached() {
        assert_eq!(Access::of(&Error::GhMissing), Some(Access::GhMissing));
        assert_eq!(Access::of(&Error::Offline("down".into())), Some(Access::Offline("down".into())));
        assert_eq!(Access::of(&Error::Auth("bad token".into())), Some(Access::NotSignedIn("bad token".into())));
        assert_eq!(Access::of(&Error::RateLimited("slow down".into())), None);
    }

    #[test]
    fn reads_what_screens_share_and_keeps_it_offline() {
        let t = Temp::new("store");
        let mut st = Store::new(None);
        st.set_ready(handle(fake_gh(&t, "branch-prs.json")), "you-dev");
        let now = Instant::now();
        let jobs = st.jobs();
        assert_eq!(jobs.iter().map(|j| (j.lane, j.tag)).collect::<Vec<_>>(), [(LANE, "gh-watch")]);
        assert!(st.busy());
        // Its answer, made from the fixtures.
        st.done(answer(To::Panel, LANE, "gh-watch", Ok(parsed("watch.json", |gh| gh.watch().unwrap()))), now);
        assert!(!st.busy());
        assert_eq!(st.branch_pr("feat/history-palette"), Some((418, PrState::Open)));
        assert_eq!(st.branch_pr("fix/scrollback-clamp"), Some((396, PrState::Merged)));
        assert_eq!(st.branch_pr("main"), None);
        assert_eq!(st.attention.as_ref().map(Vec::len), Some(3));
        // Offline: the error is kept, and so is what was read.
        assert!(st.jobs().is_empty());
        st.refresh();
        assert_eq!(st.jobs().len(), 1);
        st.done(answer::<Watch>(To::Panel, LANE, "gh-watch", Err(Error::Offline("no network".into()))), now);
        assert_eq!(st.attention.as_ref().map(Vec::len), Some(3));
        assert!(matches!(st.error, Some(Error::Offline(_))));
        assert_eq!(st.access, Access::Ready);
    }

    #[test]
    fn a_failed_first_read_waits_to_be_asked_again() {
        let t = Temp::new("backoff");
        let mut st = Store::new(None);
        st.set_ready(handle(fake_gh(&t, "")), "you-dev");
        let now = Instant::now();
        assert_eq!(st.jobs().len(), 1);
        // Offline, rate limited, timed out: nothing read yet, and still no
        // read started again by itself, however often the panel asks.
        for e in [Error::Offline("no network".into()), Error::RateLimited("slow down".into()), Error::TimedOut] {
            st.done(answer::<Watch>(To::Panel, LANE, "gh-watch", Err(e)), now);
            assert!(st.attention.is_none());
            for _ in 0..3 {
                assert!(st.jobs().is_empty(), "no read without being asked");
            }
            // `r`, Retry, the section opened: one read.
            st.refresh();
            assert_eq!(st.jobs().len(), 1);
        }
        st.done(answer::<Watch>(To::Panel, LANE, "gh-watch", Err(Error::Offline("no network".into()))), now);
        assert!(st.jobs().is_empty());
        // The periodic read asks again when it is due.
        let at = st.due(now, true).unwrap();
        assert!(st.jobs().is_empty());
        st.due(at, true);
        assert_eq!(st.jobs().len(), 1);
    }

    #[test]
    fn reads_every_few_minutes_only_while_live() {
        let t = Temp::new("due");
        let mut st = Store::new(None);
        st.set_ready(handle(fake_gh(&t, "")), "you-dev");
        let now = Instant::now();
        assert_eq!(st.due(now, false), None);
        let at = st.due(now, true).unwrap();
        assert_eq!(at, now + EVERY);
        assert!(!st.wanted.get());
        // Time has come: a read is asked, and the next is due later.
        assert_eq!(st.due(at, true), Some(at + EVERY));
        assert!(st.wanted.get());
        // Hidden or unfocused: no deadline, nothing asked.
        st.wanted.set(false);
        assert_eq!(st.due(at + EVERY * 2, false), None);
        assert!(!st.wanted.get());
    }

    #[test]
    fn the_periodic_read_waits_a_whole_while_after_the_last_finished() {
        let t = Temp::new("due-late");
        let mut st = Store::new(None);
        st.set_ready(handle(fake_gh(&t, "")), "you-dev");
        let now = Instant::now();
        assert_eq!(st.jobs().len(), 1);
        // While the first read is out: no deadline, nothing asked, however
        // late it runs.
        for later in [now, now + EVERY, now + EVERY * 3] {
            assert_eq!(st.due(later, true), None);
            assert!(!st.wanted.get());
        }
        // It finishes late: the next is a whole while after that, not at
        // once.
        let finished = now + EVERY * 3 + Duration::from_secs(7);
        st.done(answer::<Watch>(To::Panel, LANE, "gh-watch", Ok(Watch::default())), finished);
        assert_eq!(st.due(finished, true), Some(finished + EVERY));
        assert!(!st.wanted.get() && st.jobs().is_empty());
        // Due: asked once; out again; its answer pushes the next one on.
        assert_eq!(st.due(finished + EVERY, true), Some(finished + EVERY * 2));
        assert_eq!(st.jobs().len(), 1);
        assert_eq!(st.due(finished + EVERY * 2, true), None);
        let again = finished + EVERY * 2 + Duration::from_secs(1);
        st.done(answer::<Watch>(To::Panel, LANE, "gh-watch", Err(Error::Offline("no network".into()))), again);
        assert_eq!(st.due(again, true), Some(again + EVERY));
        assert!(st.jobs().is_empty());
        // A read asked by hand (`r`) counts too.
        st.refresh();
        assert_eq!(st.jobs().len(), 1);
        let by_hand = again + Duration::from_secs(60);
        st.done(answer::<Watch>(To::Panel, LANE, "gh-watch", Ok(Watch::default())), by_hand);
        assert_eq!(st.due(again + EVERY, true), Some(by_hand + EVERY));
        assert!(st.jobs().is_empty());
    }

    #[test]
    fn forgetting_keeps_the_cache_folder() {
        let mut st = Store::new(Some(PathBuf::from("/tmp/x")));
        st.access = Access::Ready;
        st.forget();
        assert_eq!(st.access, Access::Unknown);
        assert_eq!(st.cache(), Some(Path::new("/tmp/x")));
    }
}
