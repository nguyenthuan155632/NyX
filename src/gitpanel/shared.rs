//! What every screen of the Git panel shares about the repository: its
//! status (HEAD, upstream, the working tree), read by the panel itself on
//! the "index" lane, and what runs on the lanes. Screens read it through
//! `Ctx::git`; the header's sync line is made from it here.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use nyx_git::github::{Bound, Cached, LocalRepo};
use nyx_git::{Error, Head, Status};
use serde::Serialize;
use serde::de::DeserializeOwned;

use super::worker::{self, Job};
use crate::ui::git::SyncView;

/// The status as the panel's status job reads it.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Loaded {
    pub status: Status,
    /// The repository has a remote at all (push and pull need one).
    pub has_remote: bool,
}

/// The job that reads the status: coalesced, so refreshes asked while one
/// runs make one more read, not many.
pub fn status_job() -> Job {
    Job::on_repo(worker::INDEX, "status", |repo| {
        // `git remote` beside the status, not after it.
        let (status, remote) = std::thread::scope(|s| {
            let remote = s.spawn(|| has_remote(repo.root()));
            (repo.status(), remote.join().unwrap_or(false))
        });
        let status = status?;
        let has_remote = status.upstream.is_some() || remote;
        Ok(Loaded { status, has_remote })
    })
    .coalesced()
}

/// How many of the repositories' own values are kept on disk, all
/// repositories together (a few each), and for how long.
pub const LOCAL_BOUND: Bound = Bound::month(150, usize::MAX);

/// The job that saves `value` as `key` of the repository at `root` under
/// `dir` (`Store::local`), tagged `local-save`; none without a folder.
pub fn save_local<T: Serialize + Send + 'static>(root: Option<&Path>, dir: Option<&Path>, key: String, value: T) -> Option<Job> {
    let (root, dir) = (root?.to_path_buf(), dir?.to_path_buf());
    Some(Job::new(worker::CACHE, "local-save", move |_| {
        // A cache that cannot be written only loses the next quick start.
        let _ = LocalRepo::new(&root).save(&dir, &key, &Cached { value, fetched_at: epoch(SystemTime::now()) });
        LocalRepo::prune_all(&dir, LOCAL_BOUND);
        Ok::<_, Error>(())
    }))
}

/// The job that reads `key` of the repository at `root` kept under `dir`,
/// tagged `tag`: it answers `Option<Cached<T>>`, `None` when nothing
/// readable was kept. None without a folder.
pub fn load_local<T: DeserializeOwned + Send + 'static>(root: Option<&Path>, dir: Option<&Path>, tag: &'static str, key: String) -> Option<Job> {
    let (root, dir) = (root?.to_path_buf(), dir?.to_path_buf());
    Some(Job::new(worker::CACHE, tag, move |_| Ok::<_, Error>(LocalRepo::new(&root).load::<T>(&dir, &key))))
}

/// Whether the repository at `root` has a remote. nyx-git has no cheap
/// call for it (`branches` reads every branch), so `git remote` is asked
/// here, with the environment nyx-git gives git.
fn has_remote(root: &Path) -> bool {
    let mut cmd = std::process::Command::new("git");
    cmd.arg("-C").arg(root).args(["--no-optional-locks", "remote"]).env("LC_ALL", "C").env("GIT_TERMINAL_PROMPT", "0").env("GIT_OPTIONAL_LOCKS", "0");
    for name in ["GIT_DIR", "GIT_WORK_TREE", "GIT_INDEX_FILE", "GIT_OBJECT_DIRECTORY", "GIT_ALTERNATE_OBJECT_DIRECTORIES", "GIT_COMMON_DIR", "GIT_NAMESPACE"] {
        cmd.env_remove(name);
    }
    cmd.stdin(std::process::Stdio::null()).stderr(std::process::Stdio::null());
    cmd.output().is_ok_and(|o| o.status.success() && o.stdout.iter().any(|b| !b.is_ascii_whitespace()))
}

/// The repository as the panel knows it.
#[derive(Clone, Debug, Default)]
pub struct Shared {
    /// The last status read, kept on screen while the next is read.
    pub status: Option<Arc<Status>>,
    pub has_remote: bool,
    /// The last status read failed: why. Cleared by the next good read.
    pub error: Option<Error>,
    /// Lanes busy: lane → tag of the job running.
    pub running: HashMap<&'static str, &'static str>,
    /// Changes with every status read, so screens can tell new data.
    pub version: u64,
    /// `status` is the one kept on disk from the last time, shown while
    /// it is read: nothing is done with it but showing it.
    pub kept: bool,
}

impl Shared {
    /// A status read came back.
    pub fn loaded(&mut self, result: Result<Loaded, Error>) {
        match result {
            Ok(l) => {
                self.status = Some(Arc::new(l.status));
                self.has_remote = l.has_remote;
                self.error = None;
                self.kept = false;
            }
            Err(e) => self.error = Some(e),
        }
        self.version += 1;
    }

    /// Show `kept`, the status kept on disk, until the first read
    /// answers; false when one already did.
    pub fn show_kept(&mut self, kept: Loaded) -> bool {
        if self.status.is_some() || self.error.is_some() {
            return false;
        }
        self.status = Some(Arc::new(kept.status));
        self.has_remote = kept.has_remote;
        self.kept = true;
        self.version += 1;
        true
    }

    /// Nothing read yet, nothing failed yet: the first load.
    pub fn first_load(&self) -> bool {
        self.status.is_none() && self.error.is_none()
    }

    /// The tag of the job on `lane`, if one runs.
    pub fn running(&self, lane: &str) -> Option<&'static str> {
        self.running.get(lane).copied()
    }
}

/// The units of an age: from how many seconds on, its length and its
/// letter(s).
const UNITS: [(u64, u64, &str); 6] = [(60, 60, "m"), (3_600, 3_600, "h"), (86_400, 86_400, "d"), (604_800, 604_800, "w"), (2_592_000, 2_592_000, "mo"), (31_536_000, 31_536_000, "y")];

/// "now", "5m", "2h", "3d", "1w", "4mo", "2y": how long ago `secs` was,
/// as short as an age column is narrow. Every age in the panel reads so.
pub fn short_secs(secs: u64) -> String {
    match UNITS.iter().rev().find(|(from, _, _)| secs >= *from) {
        Some((_, len, unit)) => format!("{}{unit}", secs / len),
        None => "now".into(),
    }
}

/// `short_secs` of something of `then` (seconds since the epoch) at `now`.
pub fn short_age(then: i64, now: SystemTime) -> String {
    short_secs((epoch(now) - then).max(0) as u64)
}

/// "just now", "4m ago", "3h ago", "2d ago", "3w ago": how long ago `secs`
/// was, in the units of `short_secs`.
pub fn ago(secs: u64) -> String {
    match short_secs(secs).as_str() {
        "now" => "just now".into(),
        a => format!("{a} ago"),
    }
}

/// How long until `ago(secs)` says something else: the next whole unit,
/// or the next unit's start, whichever comes first.
pub fn ago_changes_in(secs: u64) -> Duration {
    let next = UNITS.iter().map(|u| u.0).find(|&from| from > secs).unwrap_or(u64::MAX);
    let step = match UNITS.iter().rev().find(|(from, _, _)| secs >= *from) {
        Some((_, len, _)) => (len - secs % len).min(next - secs),
        None => next - secs,
    };
    Duration::from_secs(step.max(1))
}

/// Seconds from `then` to `now`; 0 for a time in the future.
pub fn age(then: SystemTime, now: SystemTime) -> u64 {
    now.duration_since(then).map_or(0, |d| d.as_secs())
}

/// Seconds since the Unix epoch at `t`; 0 before it.
pub fn epoch(t: SystemTime) -> i64 {
    t.duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// "1 commit", "3 commits".
pub fn plural(n: impl Into<u64>, one: &str, many: &str) -> String {
    match n.into() {
        1 => format!("1 {one}"),
        n => format!("{n} {many}"),
    }
}

/// The first 7 characters of a SHA, as the panel shows it.
pub fn short_sha(sha: &str) -> &str {
    sha.char_indices().nth(7).map_or(sha, |(i, _)| &sha[..i])
}

/// A path's folder (with its `/`) and its name: "src/ui/" and "git.rs".
pub fn split_path(path: &str) -> (&str, &str) {
    match path.rfind('/') {
        Some(i) => (&path[..=i], &path[i + 1..]),
        None => ("", path),
    }
}

/// The header's sync line for `status` at `now`: ahead and behind its
/// upstream with the last fetch, or why there is none to compare with.
pub fn sync_view(status: &Status, now: SystemTime) -> SyncView {
    let fetched = status.last_fetch.map(|t| ago(age(t, now)));
    let mut v = SyncView { fetched, ..SyncView::default() };
    match (&status.head, &status.upstream) {
        (Head::Detached { sha }, _) => v.note = Some(format!("detached at {}", short_sha(sha))),
        (Head::Branch { sha: None, .. }, None) => v.note = Some("no commits yet".into()),
        (_, None) => v.note = Some("no upstream".into()),
        (_, Some(up)) if up.gone => v.note = Some(format!("{} is gone", up.name)),
        (_, Some(up)) => {
            v.ahead = Some(up.ahead);
            v.behind = Some(up.behind);
        }
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;
    use nyx_git::Upstream;

    pub fn status(head: Head, upstream: Option<Upstream>) -> Status {
        Status { head, upstream, base: Some("main".into()), last_fetch: None, operation: None, staged: Vec::new(), unstaged: Vec::new(), untracked: Vec::new() }
    }

    #[test]
    fn ago_reads_like_the_mockup() {
        assert_eq!(ago(0), "just now");
        assert_eq!(ago(59), "just now");
        assert_eq!(ago(120), "2m ago");
        assert_eq!(ago(3_599), "59m ago");
        assert_eq!(ago(7_300), "2h ago");
        assert_eq!(ago(3 * 86_400 + 5), "3d ago");
    }

    /// Every age of the panel reads the same: a commit's, a branch's, a
    /// pull request's, a comment's.
    #[test]
    fn ages_read_alike_everywhere() {
        let (d, w) = (86_400, 604_800);
        for (secs, want) in [
            (0, "now"),
            (59, "now"),
            (60, "1m"),
            (120, "2m"),
            (3_599, "59m"),
            (2 * 3_600, "2h"),
            (d - 1, "23h"),
            (d, "1d"),
            (3 * d, "3d"),
            (w - 1, "6d"),
            (w, "1w"),
            (14 * d, "2w"),
            (29 * d, "4w"),
            (30 * d, "1mo"),
            (70 * d, "2mo"),
            (364 * d, "12mo"),
            (365 * d, "1y"),
            (730 * d, "2y"),
            (800 * d, "2y"),
        ] {
            assert_eq!(short_secs(secs), want, "{secs}");
        }
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(10_000_000);
        assert_eq!(short_age(epoch(now) - 14 * d as i64, now), "2w");
        assert_eq!(short_age(epoch(now) + 100, now), "now", "a time in the future");
        assert_eq!(ago(730 * d), "2y ago");
        assert_eq!(ago(14 * d), "2w ago");
    }

    #[test]
    fn small_helpers() {
        assert_eq!(plural(1u32, "commit", "commits"), "1 commit");
        assert_eq!(plural(0u32, "commit", "commits"), "0 commits");
        assert_eq!(plural(3u64, "file", "files"), "3 files");
        assert_eq!(short_sha("0123456789abcdef"), "0123456");
        assert_eq!(short_sha("abc"), "abc");
        assert_eq!(split_path("src/ui/git.rs"), ("src/ui/", "git.rs"));
        assert_eq!(split_path("README.md"), ("", "README.md"));
        assert_eq!(epoch(SystemTime::UNIX_EPOCH + Duration::from_secs(42)), 42);
        assert_eq!(epoch(SystemTime::UNIX_EPOCH - Duration::from_secs(42)), 0);
    }

    /// The text is redrawn when it would change, never on a busy timer.
    #[test]
    fn ago_changes_on_its_boundaries() {
        let d = 86_400;
        for secs in [0, 1, 59, 60, 61, 119, 3_599, 3_600, 3_700, 86_399, 86_400, 200_000, 7 * d - 1, 7 * d, 29 * d + 5, 30 * d - 1, 30 * d, 364 * d + 7, 365 * d - 1, 365 * d, 800 * d] {
            let wait = ago_changes_in(secs).as_secs();
            assert!(wait >= 1);
            assert_ne!(ago(secs + wait), ago(secs), "{secs} + {wait}");
            assert_eq!(ago(secs + wait - 1), ago(secs), "{secs}: nothing changes before");
        }
    }

    #[test]
    fn sync_line_variants() {
        let now = SystemTime::UNIX_EPOCH + Duration::from_secs(1_000_000);
        let branch = Head::Branch { name: "feat/x".into(), sha: Some("a".repeat(40)) };
        let up = Upstream { name: "origin/feat/x".into(), ahead: 2, behind: 1, gone: false };
        let mut st = status(branch.clone(), Some(up.clone()));
        st.last_fetch = Some(now - Duration::from_secs(150));
        let v = sync_view(&st, now);
        assert_eq!((v.ahead, v.behind, v.fetched.as_deref(), v.note), (Some(2), Some(1), Some("2m ago"), None));
        let v = sync_view(&status(branch.clone(), None), now);
        assert_eq!((v.ahead, v.note.as_deref(), v.fetched), (None, Some("no upstream"), None));
        let v = sync_view(&status(Head::Detached { sha: "abcdef0123".into() }, Some(up.clone())), now);
        assert_eq!(v.note.as_deref(), Some("detached at abcdef0"));
        let v = sync_view(&status(Head::Branch { name: "main".into(), sha: None }, None), now);
        assert_eq!(v.note.as_deref(), Some("no commits yet"));
        let v = sync_view(&status(branch, Some(Upstream { gone: true, ..up })), now);
        assert_eq!((v.ahead, v.note.as_deref()), (None, Some("origin/feat/x is gone")));
    }

    #[test]
    fn a_failed_read_keeps_the_last_status() {
        let mut s = Shared::default();
        assert!(s.first_load());
        s.loaded(Ok(Loaded { status: status(Head::Detached { sha: "a".into() }, None), has_remote: true }));
        s.loaded(Err(Error::Other("index.lock".into())));
        assert!(s.status.is_some() && s.has_remote && s.error.is_some() && !s.first_load());
        assert_eq!(s.version, 2);
    }
}
