//! Repositories with a few changes, and a review of them.

use nyx_remote::{
    AgentTarget, ChangeKind, ChangedFile, CommitAnswer, CommitDone, DiffLine, DiscardKind, FileDiff, Finding, FindingLines, FindingMark, FindingRepair, FindingStatus,
    GitDiscarded, GitRefusal, GitStatus, Hunk, LineKind, Repo, Review, Severity,
};

use crate::{AGENT, now};

pub const API: &str = "/code/api-server";
const WEB: &str = "/code/web";

pub fn repos() -> Vec<Repo> {
    let repo = |id: &str, name: &str, branch: &str, agent: Option<&str>| Repo {
        id: id.into(),
        name: name.into(),
        folder: format!("~{id}"),
        branch: Some(branch.into()),
        agent: agent.map(Into::into),
    };
    vec![repo(API, "api-server", "fix/login-timeout", Some("agent")), repo(WEB, "web", "main", None)]
}

pub struct Changes {
    api: Vec<ChangedFile>,
    web: Vec<ChangedFile>,
    commits: usize,
    /// What was discarded, by its undo.
    discarded: Vec<(String, String, Vec<ChangedFile>)>,
}

/// As long as NyX keeps it.
const KEPT: u64 = 14 * 24 * 60 * 60;

impl Changes {
    pub fn new() -> Self {
        let file = |path: &str, kind, staged, added, removed| ChangedFile { path: path.into(), kind, staged, added, removed, from: None, discard: None };
        Self {
            api: vec![
                file("src/auth/session.ts", ChangeKind::Modified, true, 9, 2),
                file("src/auth/timeout.test.ts", ChangeKind::Modified, false, 3, 3),
                file("docs/sessions.md", ChangeKind::Untracked, false, 14, 0),
                file("src/auth/legacy.ts", ChangeKind::Deleted, false, 0, 38),
            ],
            web: vec![file("app/login/page.tsx", ChangeKind::Modified, false, 5, 1)],
            commits: 0,
            discarded: Vec::new(),
        }
    }

    fn files(&mut self, repo: &str) -> Result<&mut Vec<ChangedFile>, String> {
        match repo {
            API => Ok(&mut self.api),
            WEB => Ok(&mut self.web),
            _ => Err("this repository is not open any more".into()),
        }
    }

    pub fn status(&mut self, repo: &str) -> Result<GitStatus, String> {
        let mut files = self.files(repo)?.clone();
        for file in &mut files {
            file.discard = match file.kind {
                _ if file.staged => None,
                ChangeKind::Untracked => Some(DiscardKind::Remove),
                ChangeKind::Modified | ChangeKind::Deleted => Some(DiscardKind::Restore),
                _ => None,
            };
        }
        Ok(GitStatus { files })
    }

    /// All of them or none, as NyX does.
    pub fn discard(&mut self, repo: &str, paths: &[String]) -> Result<GitDiscarded, String> {
        let undo = format!("{}-{:08x}", now(), self.discarded.len());
        let files = self.files(repo)?;
        for path in paths {
            match files.iter().filter(|file| file.path == *path).map(|file| file.staged).min() {
                Some(false) => {}
                Some(true) => return Err(format!("{path} is staged: unstage it first")),
                None => return Err(format!("{path} has no changes to discard")),
            }
        }
        let (gone, left): (Vec<_>, Vec<_>) = files.drain(..).partition(|file| !file.staged && paths.contains(&file.path));
        *files = left;
        let discarded = gone.len() as u32;
        self.discarded.push((undo.clone(), repo.into(), gone));
        Ok(GitDiscarded { discarded, undo, kept_until: now() + KEPT })
    }

    pub fn undo_discard(&mut self, repo: &str, undo: &str) -> Result<(), String> {
        let at = self.discarded.iter().position(|(id, of, _)| id == undo && of == repo);
        let at = at.ok_or("What was discarded is not kept any more: it was put back, is older than 14 days, or made room for newer")?;
        let (_, _, files) = self.discarded.remove(at);
        self.files(repo)?.extend(files);
        Ok(())
    }

    pub fn stage(&mut self, repo: &str, paths: &[String], staged: bool) -> Result<(), String> {
        self.files(repo)?.iter_mut().filter(|file| paths.contains(&file.path)).for_each(|file| file.staged = staged);
        Ok(())
    }

    pub fn commit(&mut self, repo: &str, message: &str) -> Result<CommitAnswer, String> {
        let refused = |what: &str, words: &str| Ok(CommitAnswer::Refused(GitRefusal { what: what.into(), words: words.into() }));
        if message.to_lowercase().contains("refuse") {
            return refused("The pre-commit hook failed.", "> eslint src\n\nsrc/auth/session.ts\n  41:3  error  Unexpected console statement  no-console\n\n1 problem (1 error)\nhusky - pre-commit hook exited with code 1");
        }
        let files = self.files(repo)?;
        let staged = files.iter().filter(|file| file.staged).count() as u32;
        if staged == 0 {
            return refused("Nothing is staged.", "nothing added to commit");
        }
        files.retain(|file| !file.staged);
        self.commits += 1;
        Ok(CommitAnswer::Done(CommitDone { id: format!("4f2a9{:02x}", self.commits), summary: message.lines().next().unwrap_or_default().into(), files: staged }))
    }
}

pub fn diff(path: &str) -> FileDiff {
    FileDiff { path: path.into(), hunks: vec![hunk()], truncated: false, binary: false }
}

fn hunk() -> Hunk {
    let line = |kind, old, new, text: &str| DiffLine { kind, old, new, text: text.into() };
    Hunk {
        old_start: 39,
        new_start: 39,
        section: Some("export class SessionStore".into()),
        lines: vec![
            line(LineKind::Context, Some(39), Some(39), ""),
            line(LineKind::Context, Some(40), Some(40), "export function isExpired(session: Session) {"),
            line(LineKind::Removed, Some(41), None, "  return session.expires < Date.now() / 1000"),
            line(LineKind::Added, None, Some(41), "  const now = Date.now()"),
            line(LineKind::Added, None, Some(42), "  return session.expires <= now"),
            line(LineKind::Context, Some(42), Some(43), "}"),
        ],
    }
}

pub struct Reviews(Vec<Review>);

impl Reviews {
    pub fn new() -> Self {
        let finding = |id: &str, severity, title: &str, text: &str| Finding {
            id: id.into(),
            reviewer: "agent".into(),
            severity,
            title: title.into(),
            text: text.into(),
            path: "src/auth/session.ts".into(),
            start: 41,
            end: 42,
            ..Finding::default()
        };
        Self(vec![Review {
            id: "r1".into(),
            title: "Review of fix/login-timeout".into(),
            subject: "fix/login-timeout".into(),
            repo: Some(API.into()),
            reviewers: vec!["agent".into()],
            at: now(),
            files_read: Some(4),
            files: Some(4),
            findings: vec![
                finding("f1", Severity::High, "Seconds are compared with milliseconds", "`expires` is in seconds everywhere else, so no session ever ends."),
                finding("f2", Severity::Medium, "The clock is read twice", "Two calls of `Date.now()` may differ. Read it once."),
                Finding { stale: true, ..finding("f3", Severity::Low, "The name says little", "`isExpired` could be `hasEnded`, as in `Token`.") },
            ],
            ..Review::default()
        }])
    }

    pub fn list(&self) -> Vec<Review> {
        self.0.clone()
    }

    fn finding(&mut self, id: &str) -> Result<&mut Finding, String> {
        self.0.iter_mut().flat_map(|review| &mut review.findings).find(|finding| finding.id == id).ok_or_else(|| "there is no such finding any more".into())
    }

    pub fn lines(&mut self, id: &str, now: bool) -> Result<FindingLines, String> {
        Ok(FindingLines { hunk: hunk(), stale: self.finding(id)?.stale && !now })
    }

    pub fn mark(&mut self, id: &str, mark: FindingMark) -> Result<(), String> {
        self.finding(id)?.status = match mark {
            FindingMark::Acknowledge => FindingStatus::Acknowledged,
            FindingMark::Dismiss => FindingStatus::Dismissed,
            FindingMark::Reopen => FindingStatus::Open,
        };
        Ok(())
    }

    pub fn assign(&mut self, ids: &[String]) -> Result<(), String> {
        for id in ids {
            let finding = self.finding(id)?;
            (finding.status, finding.assignee) = (FindingStatus::Assigned, Some("agent".into()));
        }
        Ok(())
    }

    pub fn repair(&mut self, ids: &[String]) {
        for id in ids {
            if let Ok(finding) = self.finding(id) {
                finding.status = FindingStatus::Resolved;
                finding.repair = Some(FindingRepair { by: "agent".into(), at: now(), note: Some("Reads the clock once, in milliseconds.".into()) });
            }
        }
    }
}

pub fn agents() -> Vec<AgentTarget> {
    let target = |pane, name: &str, note: &str| AgentTarget { pane, name: name.into(), note: note.into() };
    vec![target(Some(AGENT), "agent", "In api-server, knows this change"), target(None, "New agent", "Opens a tab")]
}
