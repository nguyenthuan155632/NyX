//! What every screen of the Git panel shares about the repository: its
//! status (HEAD, upstream, the working tree), read by the panel itself on
//! the "index" lane, and what runs on the lanes. Screens read it through
//! `Ctx::git`; the header's sync line is made from it here.

use std::collections::HashMap;
use std::path::Path;
use std::sync::Arc;
use std::time::{Duration, SystemTime};

use nyx_git::{Error, Head, Status};

use super::worker::{self, Job};
use crate::ui::git::SyncView;

/// The status as the panel's status job reads it.
#[derive(Clone, Debug, PartialEq)]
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
}

impl Shared {
    /// A status read came back.
    pub fn loaded(&mut self, result: Result<Loaded, Error>) {
        match result {
            Ok(l) => {
                self.status = Some(Arc::new(l.status));
                self.has_remote = l.has_remote;
                self.error = None;
            }
            Err(e) => self.error = Some(e),
        }
        self.version += 1;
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

/// "just now", "4m ago", "3h ago", "2d ago": how long ago `secs` was.
pub fn ago(secs: u64) -> String {
    match secs {
        0..60 => "just now".into(),
        60..3_600 => format!("{}m ago", secs / 60),
        3_600..86_400 => format!("{}h ago", secs / 3_600),
        _ => format!("{}d ago", secs / 86_400),
    }
}

/// How long until `ago(secs)` says something else.
pub fn ago_changes_in(secs: u64) -> Duration {
    let step = match secs {
        0..60 => 60 - secs,
        60..3_600 => 60 - secs % 60,
        3_600..86_400 => 3_600 - secs % 3_600,
        _ => 86_400 - secs % 86_400,
    };
    Duration::from_secs(step.max(1))
}

/// Seconds from `then` to `now`; 0 for a time in the future.
pub fn age(then: SystemTime, now: SystemTime) -> u64 {
    now.duration_since(then).map_or(0, |d| d.as_secs())
}

/// The header's sync line for `status` at `now`: ahead and behind its
/// upstream with the last fetch, or why there is none to compare with.
pub fn sync_view(status: &Status, now: SystemTime) -> SyncView {
    let fetched = status.last_fetch.map(|t| ago(age(t, now)));
    let mut v = SyncView { fetched, ..SyncView::default() };
    match (&status.head, &status.upstream) {
        (Head::Detached { sha }, _) => v.note = Some(format!("detached at {}", &sha[..sha.len().min(7)])),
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

    /// The text is redrawn when it would change, never on a busy timer.
    #[test]
    fn ago_changes_on_its_boundaries() {
        for secs in [0, 1, 59, 60, 61, 119, 3_599, 3_600, 3_700, 86_399, 86_400, 200_000] {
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
