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

use std::cell::Cell;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

use nyx_git::Error;
use nyx_git::github::{Attention, BranchPr, GitHub, PrState, RepoInfo, find_branch_pr};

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
/// The lane of what changes GitHub or the checkout: merge, comment,
/// reply, resolve, checkout. One at a time.
pub const WRITE_LANE: &str = "github-write";

/// How often the store reads again while the panel shows.
pub const EVERY: Duration = Duration::from_secs(180);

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

/// The answer of the sign-in check.
pub struct Checked {
    gh: GitHub,
    /// Who is signed in, or why that is not known (offline, signed out).
    login: Result<String, Error>,
    info: Option<RepoInfo>,
}

/// The answer of a read of what the screens share.
struct Watched {
    attention: Vec<Attention>,
    branches: Vec<BranchPr>,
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
    /// The last read failed with this (offline, rate limited): what was
    /// read before is kept.
    pub error: Option<Error>,
    /// Bumped at each read the store starts: screens showing GitHub data
    /// read theirs again when it moves.
    pub round: u64,
    /// The gh to run in place of the one found (tests).
    program: Option<PathBuf>,
    /// Where lists are cached for offline use.
    cache: Option<PathBuf>,
    /// A read was asked for (`refresh`), not started yet.
    wanted: Cell<bool>,
    /// A read is out.
    reading: bool,
    /// When the next periodic read is due while the panel shows: a while
    /// after the last read finished.
    next: Option<Instant>,
    /// Never reads (a test's panel, until it says how to reach GitHub).
    idle: bool,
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
            error: None,
            round: 0,
            program: None,
            cache,
            wanted: Cell::new(false),
            reading: false,
            next: None,
            idle: false,
        }
    }

    /// A store that reads nothing (the panels of tests).
    pub fn idle() -> Store {
        Store { idle: true, ..Store::new(None) }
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

    /// The folder lists are cached in.
    pub fn cache(&self) -> Option<&Path> {
        self.cache.as_deref()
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

    /// A read is asked for or out.
    #[cfg(test)]
    pub fn busy(&self) -> bool {
        self.reading || self.access == Access::Checking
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

    /// The jobs to start now: the sign-in check when it was never made (or
    /// failed and a read is asked), else a read when one is asked.
    pub fn jobs(&mut self) -> Vec<Job> {
        if self.idle {
            return Vec::new();
        }
        let asked = self.wanted.get();
        let checked = matches!(self.access, Access::Ready | Access::NotGitHub);
        if self.access == Access::Checking || self.reading {
            return Vec::new();
        }
        if !checked {
            if self.access != Access::Unknown && !asked {
                return Vec::new();
            }
            self.wanted.set(false);
            self.access = Access::Checking;
            self.round += 1;
            let program = self.program.clone();
            let job = Job::on_repo(LANE, "gh-access", move |repo| {
                let mut gh = GitHub::for_repo(repo)?;
                if program.is_some() {
                    gh.set_program(program);
                }
                // The handle is kept when the check fails: offline, the
                // cached lists of the repository still show.
                let login = gh.auth();
                // The settings are a nicety (merge methods, the viewer's
                // name): the panel works without them.
                let info = login.as_ref().ok().and_then(|_| gh.repo_info().ok());
                Ok(Checked { gh, login, info })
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
        vec![Job::new(LANE, "gh-watch", move |_| Ok(Watched { attention: gh.needs_attention()?, branches: gh.branch_pull_requests()? })).coalesced()]
    }

    /// The answer of one of the store's jobs, come at `now`; false when
    /// `d` is not one.
    pub fn done(&mut self, d: Done, now: Instant) -> bool {
        match d.tag {
            "gh-access" => {
                match d.take::<Checked>() {
                    Ok(Checked { gh, login: Ok(login), info }) => {
                        self.handle = Some(gh);
                        self.login = Some(login);
                        self.info = info;
                        self.access = Access::Ready;
                        self.error = None;
                        // What the screens share is read right after.
                        self.wanted.set(true);
                    }
                    Ok(Checked { gh, login: Err(e), .. }) => {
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
                match d.take::<Watched>() {
                    Ok(w) => {
                        self.attention = Some(w.attention);
                        self.branch_prs = w.branches;
                        self.fetched = Some(SystemTime::now());
                        self.error = None;
                    }
                    Err(e) => {
                        // Signed out since: the check is made again on the
                        // next read.
                        if let Some(Access::NotSignedIn(m)) = Access::of(&e) {
                            self.access = Access::NotSignedIn(m);
                        }
                        self.error = Some(e);
                    }
                }
                true
            }
            _ => false,
        }
    }

    /// The panel follows another repository: nothing of this one is kept.
    pub fn forget(&mut self) {
        let (program, cache) = (self.program.take(), self.cache.take());
        *self = Store::new(cache);
        self.program = program;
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
        self.next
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
        Checked { gh, login, info: None }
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

    #[test]
    fn checks_once_and_again_only_after_a_failure() {
        let mut st = Store::new(None);
        let now = Instant::now();
        let jobs = st.jobs();
        assert_eq!(jobs.iter().map(|j| j.tag).collect::<Vec<_>>(), ["gh-access"]);
        assert_eq!(st.access, Access::Checking);
        // Nothing more while it runs, asked or not.
        st.refresh();
        assert!(st.jobs().is_empty());
        st.done(answer::<Checked>(To::Panel, LANE, "gh-access", Err(Error::NotSignedIn("github.com".into()))), now);
        assert_eq!(st.access, Access::NotSignedIn("github.com".into()));
        // A failed check is made again only when a read is asked.
        st.wanted.set(false);
        assert!(st.jobs().is_empty());
        st.refresh();
        assert_eq!(st.jobs().len(), 1);
        st.done(answer::<Checked>(To::Panel, LANE, "gh-access", Err(Error::NotFound("no GitHub remote".into()))), now);
        assert_eq!(st.access, Access::NotGitHub);
        // Not on GitHub: never checked again, nothing read.
        st.refresh();
        assert!(st.jobs().is_empty());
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
        let branches = parsed("branch-prs.json", |gh| gh.branch_pull_requests().unwrap());
        let attention = parsed("attention.json", |gh| gh.needs_attention().unwrap());
        st.done(answer(To::Panel, LANE, "gh-watch", Ok(Watched { attention, branches })), now);
        assert!(!st.busy());
        assert_eq!(st.branch_pr("feat/history-palette"), Some((418, PrState::Open)));
        assert_eq!(st.branch_pr("fix/scrollback-clamp"), Some((396, PrState::Merged)));
        assert_eq!(st.branch_pr("main"), None);
        assert_eq!(st.attention.as_ref().map(Vec::len), Some(3));
        // Offline: the error is kept, and so is what was read.
        assert!(st.jobs().is_empty());
        st.refresh();
        assert_eq!(st.jobs().len(), 1);
        st.done(answer::<Watched>(To::Panel, LANE, "gh-watch", Err(Error::Offline("no network".into()))), now);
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
            st.done(answer::<Watched>(To::Panel, LANE, "gh-watch", Err(e)), now);
            assert!(st.attention.is_none());
            for _ in 0..3 {
                assert!(st.jobs().is_empty(), "no read without being asked");
            }
            // `r`, Retry, the section opened: one read.
            st.refresh();
            assert_eq!(st.jobs().len(), 1);
        }
        st.done(answer::<Watched>(To::Panel, LANE, "gh-watch", Err(Error::Offline("no network".into()))), now);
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
        st.done(answer::<Watched>(To::Panel, LANE, "gh-watch", Ok(Watched { attention: Vec::new(), branches: Vec::new() })), finished);
        assert_eq!(st.due(finished, true), Some(finished + EVERY));
        assert!(!st.wanted.get() && st.jobs().is_empty());
        // Due: asked once; out again; its answer pushes the next one on.
        assert_eq!(st.due(finished + EVERY, true), Some(finished + EVERY * 2));
        assert_eq!(st.jobs().len(), 1);
        assert_eq!(st.due(finished + EVERY * 2, true), None);
        let again = finished + EVERY * 2 + Duration::from_secs(1);
        st.done(answer::<Watched>(To::Panel, LANE, "gh-watch", Err(Error::Offline("no network".into()))), again);
        assert_eq!(st.due(again, true), Some(again + EVERY));
        assert!(st.jobs().is_empty());
        // A read asked by hand (`r`) counts too.
        st.refresh();
        assert_eq!(st.jobs().len(), 1);
        let by_hand = again + Duration::from_secs(60);
        st.done(answer::<Watched>(To::Panel, LANE, "gh-watch", Ok(Watched { attention: Vec::new(), branches: Vec::new() })), by_hand);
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
