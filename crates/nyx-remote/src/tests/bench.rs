//! A Mac with repositories and reviews that a test sets.

use std::ops::Deref;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::mac::{Fake, Folder, Hand, Mac, times};
use crate::timing::Timing;
use crate::{
    AgentTarget, ChangeKind, ChangedFile, CommitAnswer, FileDiff, FindingLines, FindingMark, GitDiscarded, GitRefusal, GitStatus, Host, Notice, Repo, Review, Workspace,
    feature,
};

/// The repository for which the made-up host panics.
pub(super) const BROKEN: &str = "broken";
/// The one whose agent thinks about a message for as long as somebody waits.
pub(super) const THINKS: &str = "thinks";

/// Whatever is `Err` is why it cannot be told.
pub(super) struct Bench {
    pub usual: Arc<Fake>,
    pub repos: Mutex<Result<Vec<Repo>, String>>,
    /// The same for every repository.
    pub status: Mutex<Result<GitStatus, String>>,
    pub diff: Mutex<FileDiff>,
    pub commit: Mutex<CommitAnswer>,
    pub message: Mutex<String>,
    pub reviews: Mutex<Result<Vec<Review>, String>>,
    pub agents: Mutex<Result<Vec<AgentTarget>, String>>,
    pub lines: Mutex<FindingLines>,
    /// How often a status, or the reviews, were asked for.
    pub looked: AtomicUsize,
    /// Locked by a test that wants what takes long to take long.
    pub hold: Mutex<()>,
}

impl Bench {
    pub(super) fn looked(&self) -> usize {
        self.looked.load(Ordering::SeqCst)
    }
}

impl Host for Bench {
    fn workspace(&self) -> Result<Workspace, String> {
        self.usual.workspace()
    }

    fn new_tab(&self, window: u64) -> Result<(), String> {
        self.usual.new_tab(window)
    }

    fn answer(&self, pane: u64, text: &str) -> Result<(), String> {
        self.usual.answer(pane, text)
    }

    fn features(&self) -> &'static [&'static str] {
        &[feature::GIT, feature::GIT_DISCARD, feature::FINDINGS]
    }

    fn git_repos(&self) -> Result<Vec<Repo>, String> {
        self.repos.lock().unwrap().clone()
    }

    fn git_status(&self, repo: &str) -> Result<GitStatus, String> {
        self.looked.fetch_add(1, Ordering::SeqCst);
        let status = self.status.lock().unwrap().clone()?;
        assert!(repo != BROKEN || status.files.is_empty(), "the test wants it");
        Ok(status)
    }

    fn git_refresh(&self, repo: &str) -> Result<(), String> {
        self.usual.act(format!("refresh {repo}"))
    }

    fn git_diff(&self, repo: &str, path: &str, staged: bool) -> Result<FileDiff, String> {
        self.usual.act(format!("diff {path} of {repo} {staged}"))?;
        Ok(self.diff.lock().unwrap().clone())
    }

    fn git_stage(&self, repo: &str, paths: &[String]) -> Result<(), String> {
        self.usual.act(format!("stage {paths:?} of {repo}"))
    }

    fn git_unstage(&self, repo: &str, paths: &[String]) -> Result<(), String> {
        self.usual.act(format!("unstage {paths:?} of {repo}"))
    }

    fn git_discard(&self, repo: &str, paths: &[String]) -> Result<GitDiscarded, String> {
        self.usual.act(format!("discard {paths:?} of {repo}"))?;
        Ok(GitDiscarded { discarded: paths.len() as u32, undo: "u1".into(), kept_until: 1_800_000_000 })
    }

    fn git_undo_discard(&self, repo: &str, undo: &str) -> Result<(), String> {
        self.usual.act(format!("undo {undo} of {repo}"))
    }

    fn git_commit(&self, repo: &str, message: &str) -> Result<CommitAnswer, String> {
        assert_ne!(repo, BROKEN, "the test wants it");
        self.usual.act(format!("commit {message:?} in {repo}"))?;
        let _hold = self.hold.lock();
        Ok(self.commit.lock().unwrap().clone())
    }

    fn git_write_message(&self, repo: &str, gone: &dyn Fn() -> bool) -> Result<String, String> {
        self.usual.act(format!("write for {repo}"))?;
        if repo == THINKS {
            while !gone() {
                std::thread::sleep(Duration::from_millis(5));
            }
            self.usual.act("nobody waits".into())?;
        }
        let _hold = self.hold.lock();
        Ok(self.message.lock().unwrap().clone())
    }

    fn git_ask_to_mend(&self, repo: &str, refusal: &GitRefusal) -> Result<(), String> {
        self.usual.act(format!("mend {:?} {:?} in {repo}", refusal.what, refusal.words))
    }

    fn findings_reviews(&self) -> Result<Vec<Review>, String> {
        self.looked.fetch_add(1, Ordering::SeqCst);
        self.reviews.lock().unwrap().clone()
    }

    fn findings_refresh(&self) -> Result<(), String> {
        self.usual.act("refresh".into())
    }

    fn finding_lines(&self, finding: &str, now: bool) -> Result<FindingLines, String> {
        self.usual.act(format!("lines of {finding} {now}"))?;
        Ok(self.lines.lock().unwrap().clone())
    }

    fn finding_repair_diff(&self, finding: &str) -> Result<FileDiff, String> {
        self.usual.act(format!("repair of {finding}"))?;
        Ok(self.diff.lock().unwrap().clone())
    }

    fn finding_mark(&self, finding: &str, mark: FindingMark) -> Result<(), String> {
        self.usual.act(format!("{mark:?} {finding}"))
    }

    fn finding_review_again(&self, finding: &str) -> Result<(), String> {
        self.usual.act(format!("again {finding}"))
    }

    fn findings_agents(&self) -> Result<Vec<AgentTarget>, String> {
        self.agents.lock().unwrap().clone()
    }

    fn findings_repair_text(&self, findings: &[String]) -> Result<String, String> {
        self.usual.act(format!("text for {findings:?}"))?;
        Ok(self.message.lock().unwrap().clone())
    }

    fn findings_ask_repair(&self, findings: &[String], pane: Option<u64>, note: Option<&str>) -> Result<(), String> {
        self.usual.act(format!("repair {findings:?} by {pane:?} {note:?}"))
    }

    fn findings_ask_review(&self, pane: Option<u64>, note: Option<&str>) -> Result<(), String> {
        self.usual.act(format!("review by {pane:?} {note:?}"))
    }

    fn findings_continue_review(&self, review: &str) -> Result<(), String> {
        self.usual.act(format!("go on with {review}"))
    }

    fn notice(&self, what: Notice) {
        self.usual.notice(what);
    }
}

pub(super) fn repo(id: &str) -> Repo {
    Repo { id: id.into(), name: "shop".into(), folder: "~/shop".into(), branch: Some("main".into()), agent: None }
}

/// A status with one changed file, at `path`.
pub(super) fn changed(path: &str) -> GitStatus {
    GitStatus { files: vec![ChangedFile { path: path.into(), kind: ChangeKind::Modified, staged: false, added: 3, removed: 1, from: None, discard: None }] }
}

/// A [`Mac`] whose host is a [`Bench`].
pub(super) struct Works {
    mac: Mac,
    pub bench: Arc<Bench>,
}

impl Deref for Works {
    type Target = Mac;

    fn deref(&self) -> &Mac {
        &self.mac
    }
}

impl Works {
    pub(super) fn new() -> Self {
        Self::with(times())
    }

    pub(super) fn with(timing: Timing) -> Self {
        let mut made = None;
        let clock = Arc::new(Hand::new());
        let timing = Timing { clock: clock.clone(), ..timing };
        let mac = Mac::hosted(Folder::new(), timing, clock, |usual| {
            let bench = Arc::new(Bench {
                usual,
                repos: Mutex::new(Ok(vec![repo("r1")])),
                status: Mutex::new(Ok(GitStatus::default())),
                diff: Mutex::default(),
                commit: Mutex::new(CommitAnswer::Refused(GitRefusal::default())),
                message: Mutex::default(),
                reviews: Mutex::new(Ok(Vec::new())),
                agents: Mutex::new(Ok(Vec::new())),
                lines: Mutex::default(),
                looked: AtomicUsize::new(0),
                hold: Mutex::default(),
            });
            made = Some(bench.clone());
            bench
        });
        Self { mac, bench: made.unwrap() }
    }

    /// Have `repo` be as `status` says, and say so.
    pub(super) fn becomes(&self, repo: &str, status: Result<GitStatus, String>) {
        *self.bench.status.lock().unwrap() = status;
        self.server.git_changed(repo);
    }
}
