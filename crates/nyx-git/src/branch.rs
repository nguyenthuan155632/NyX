//! Branches: local and remote lists with their state, the base branch,
//! remote URLs, and the branch actions.

use std::collections::HashSet;
use std::time::Duration;

use crate::error::{Error, Result};
use crate::repo::Repo;
use crate::run::{self, check_rev, rows};
use crate::status::{HINT_TIMEOUT, Upstream};

/// A branch with no commits for this long is stale.
const STALE_AFTER: i64 = 90 * 24 * 60 * 60;

/// A local branch.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Branch {
    /// The name, such as `feat/history-palette`.
    pub name: String,
    /// The SHA of its last commit.
    pub sha: String,
    /// It is checked out.
    pub current: bool,
    /// Its upstream with ahead/behind, if it has one. That may be another
    /// local branch (`git branch --track feat main`); see
    /// [`upstream_remote`](Branch::upstream_remote).
    pub upstream: Option<Upstream>,
    /// The remote the upstream is on (`%(upstream:remotename)`), such as
    /// `origin`, when the upstream is a branch on a remote. `None` without
    /// an upstream, and when the upstream is a local branch: then there is
    /// no remote branch to delete with it, and
    /// [`Repo::push_branch`](crate::Repo::push_branch) does not push to it.
    pub upstream_remote: Option<String>,
    /// The upstream's branch name on that remote, such as `main` or
    /// `release/1.0` (the remote's name may itself hold a `/`, so this is
    /// not the upstream's short name split at the first one). Set exactly
    /// when [`upstream_remote`](Branch::upstream_remote) is.
    pub upstream_branch: Option<String>,
    /// Subject of its last commit.
    pub subject: String,
    /// Commit time of its last commit, in seconds since the Unix epoch.
    pub time: i64,
    /// Every commit on it is in the base branch, and it is not the base
    /// branch itself: safe to delete.
    pub merged: bool,
    /// Not current, and no commits for about three months.
    pub stale: bool,
}

/// A remote-tracking branch.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct RemoteBranch {
    /// The remote's name, such as `origin`.
    pub remote: String,
    /// The branch name on the remote, such as `main`.
    pub branch: String,
    /// The SHA of its last commit.
    pub sha: String,
    /// Subject of its last commit.
    pub subject: String,
    /// Commit time of its last commit, in seconds since the Unix epoch.
    pub time: i64,
}

impl RemoteBranch {
    /// The short name, such as `origin/main`.
    pub fn name(&self) -> String {
        format!("{}/{}", self.remote, self.branch)
    }
}

/// Where a remote's repository is hosted, from its URL.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct RemoteUrl {
    /// The host, lower case, without user or port: `github.com`.
    pub host: String,
    /// The owner, or for nested groups every path segment but the last.
    pub owner: String,
    /// The repository name without `.git`.
    pub repo: String,
}

impl RemoteUrl {
    /// The display form, such as `github.com/nyx-term/nyx`.
    pub fn display(&self) -> String {
        format!("{}/{}/{}", self.host, self.owner, self.repo)
    }
}

/// A remote and its branches.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Remote {
    /// The remote's name, such as `origin`.
    pub name: String,
    /// Its fetch URL as configured.
    pub url: Option<String>,
    /// The URL parsed into host, owner and repository, when it is one.
    pub location: Option<RemoteUrl>,
    /// Its branches, most recent first.
    pub branches: Vec<RemoteBranch>,
}

/// Everything the Branches screen lists.
#[derive(Clone, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Branches {
    /// Local branches: the current one first, then by most recent commit,
    /// merged and stale branches last.
    pub local: Vec<Branch>,
    /// Remotes, `origin` first, then by name.
    pub remotes: Vec<Remote>,
    /// The base branch's name, as in [`Status::base`](crate::Status::base).
    pub base: Option<String>,
}

/// How many commits deleting a branch would lose.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct UniqueCommits {
    /// Commits on the branch that are on no other local branch, remote
    /// branch or tag: lost if the branch is deleted.
    pub local_only: u32,
    /// The same when its upstream branch on the remote is deleted too.
    pub with_upstream: u32,
}

/// The base branch: its short name and the ref to compare with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Base {
    pub name: String,
    pub rev: String,
}

/// Parses a remote URL in any form git accepts for a hosted repository:
/// `https://host/owner/repo.git`, `ssh://git@host:22/owner/repo.git`,
/// `git@host:owner/repo.git`, `git://host/owner/repo`. `None` for local
/// paths and URLs without an owner and a repository.
pub(crate) fn parse_remote_url(url: &str) -> Option<RemoteUrl> {
    let url = url.trim();
    let (authority, path) = if let Some((scheme, rest)) = url.split_once("://") {
        if scheme.eq_ignore_ascii_case("file") {
            return None;
        }
        let (authority, path) = rest.split_once('/')?;
        (authority, path)
    } else {
        // scp-like: [user@]host:path, with no slash before the colon.
        let colon = url.find(':')?;
        if url[..colon].contains('/') || url.starts_with('/') {
            return None;
        }
        (&url[..colon], &url[colon + 1..])
    };
    let host = authority.rsplit('@').next()?;
    let host = match host.strip_prefix('[') {
        Some(v6) => v6.split(']').next()?,
        None => host.split(':').next()?,
    };
    if host.is_empty() {
        return None;
    }
    let path = path.trim_matches('/');
    let path = path.strip_suffix(".git").unwrap_or(path);
    let path = path.trim_start_matches('~');
    let (owner, repo) = path.rsplit_once('/')?;
    let owner = owner.trim_matches('/');
    if owner.is_empty() || repo.is_empty() {
        return None;
    }
    Some(RemoteUrl { host: host.to_ascii_lowercase(), owner: owner.to_string(), repo: repo.to_string() })
}

/// Parses `%(upstream:track,nobracket)`: `ahead 2, behind 1`, `gone`, or
/// nothing when even.
fn parse_track(track: &str, name: String) -> Upstream {
    let mut up = Upstream { name, ..Upstream::default() };
    for part in track.split(',') {
        let mut words = part.split_whitespace();
        match (words.next(), words.next()) {
            (Some("ahead"), Some(n)) => up.ahead = n.parse().unwrap_or(0),
            (Some("behind"), Some(n)) => up.behind = n.parse().unwrap_or(0),
            (Some("gone"), _) => up.gone = true,
            _ => {}
        }
    }
    up
}

/// Format for local branches: 9 fields.
const LOCAL_FORMAT: &str = "--format=%(refname)%00%(objectname)%00%(HEAD)%00%(upstream:short)%00%(upstream:track,nobracket)%00%(committerdate:unix)%00%(contents:subject)%00%(upstream:remotename)%00%(upstream:remoteref)%00";
/// Format for remote branches: 5 fields.
const REMOTE_FORMAT: &str = "--format=%(refname)%00%(objectname)%00%(committerdate:unix)%00%(contents:subject)%00%(symref)%00";

/// The records of a format of `n` fields; an error when they broke off.
fn records(bytes: &[u8], n: usize) -> Result<Vec<Vec<String>>> {
    let text = |row: Vec<&[u8]>| row.into_iter().map(|f| String::from_utf8_lossy(f).into_owned()).collect();
    Ok(rows(bytes, n)?.into_iter().map(text).collect())
}

/// Parses local branches; `merged` holds the full refnames merged into the
/// base, `base` is the base branch's short name.
pub(crate) fn parse_local(bytes: &[u8], merged: &HashSet<String>, base: Option<&str>, now: i64) -> Result<Vec<Branch>> {
    let mut out: Vec<Branch> = records(bytes, 9)?
        .into_iter()
        .filter_map(|r| {
            let name = r[0].strip_prefix("refs/heads/")?.to_string();
            let current = r[2] == "*";
            let time = r[5].trim().parse().unwrap_or(0);
            let upstream = (!r[3].is_empty()).then(|| parse_track(&r[4], r[3].clone()));
            // A local upstream has the remote ".".
            let on_remote = upstream.as_ref().and_then(|_| Some((r[7].as_str(), r[8].strip_prefix("refs/heads/")?))).filter(|(remote, _)| !remote.is_empty() && *remote != ".");
            Some(Branch {
                upstream_remote: on_remote.map(|(remote, _)| remote.to_string()),
                upstream_branch: on_remote.map(|(_, branch)| branch.to_string()),
                merged: merged.contains(&r[0]) && Some(name.as_str()) != base,
                stale: !current && now - time > STALE_AFTER,
                sha: r[1].clone(),
                subject: r[6].clone(),
                name,
                current,
                upstream,
                time,
            })
        })
        .collect();
    out.sort_by(|a, b| {
        let rank = |x: &Branch| if x.current { 0 } else if x.merged || x.stale { 2 } else { 1 };
        rank(a).cmp(&rank(b)).then(b.time.cmp(&a.time)).then(a.name.cmp(&b.name))
    });
    Ok(out)
}

/// Parses `git config -z --get-regexp` output for remote URLs into
/// `(name, url)` pairs; an error when it broke off.
pub(crate) fn parse_remote_urls(bytes: &[u8]) -> Result<Vec<(String, String)>> {
    let pair = |rec: &[u8]| {
        let rec = String::from_utf8_lossy(rec);
        let (key, value) = rec.split_once('\n')?;
        let name = key.strip_prefix("remote.")?.strip_suffix(".url")?;
        Some((name.to_string(), value.to_string()))
    };
    Ok(run::records(bytes)?.filter_map(pair).collect())
}

/// Groups remote branches under their remotes. Remote names may contain
/// `/`, so the longest known remote name that prefixes the ref wins.
pub(crate) fn parse_remotes(bytes: &[u8], urls: Vec<(String, String)>) -> Result<Vec<Remote>> {
    let mut remotes: Vec<Remote> = Vec::new();
    for (name, url) in urls {
        if !remotes.iter().any(|r| r.name == name) {
            remotes.push(Remote { location: parse_remote_url(&url), url: Some(url), name, branches: Vec::new() });
        }
    }
    for r in records(bytes, 5)? {
        if !r[4].is_empty() {
            // origin/HEAD and other symbolic refs.
            continue;
        }
        let Some(short) = r[0].strip_prefix("refs/remotes/") else { continue };
        let known = remotes.iter().map(|r| r.name.as_str()).filter(|n| short.starts_with(&format!("{n}/"))).max_by_key(|n| n.len()).map(String::from);
        let (remote, branch) = match known {
            Some(remote) => {
                let branch = short[remote.len() + 1..].to_string();
                (remote, branch)
            }
            None => match short.split_once('/') {
                Some((remote, branch)) => (remote.to_string(), branch.to_string()),
                None => continue,
            },
        };
        let entry = match remotes.iter().position(|x| x.name == remote) {
            Some(i) => &mut remotes[i],
            None => {
                remotes.push(Remote { name: remote.clone(), url: None, location: None, branches: Vec::new() });
                remotes.last_mut().expect("just pushed")
            }
        };
        entry.branches.push(RemoteBranch { remote, branch, sha: r[1].clone(), time: r[2].trim().parse().unwrap_or(0), subject: r[3].clone() });
    }
    for remote in &mut remotes {
        remote.branches.sort_by(|a, b| b.time.cmp(&a.time).then(a.branch.cmp(&b.branch)));
    }
    remotes.sort_by(|a, b| (a.name != "origin", &a.name).cmp(&(b.name != "origin", &b.name)));
    Ok(remotes)
}

/// Where pushing a local branch writes, from [`Repo::push_target`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct PushTarget {
    /// The remote pushed to, such as `origin`.
    pub remote: String,
    /// The branch written on that remote, such as `feat/x`.
    pub branch: String,
    /// The remote-tracking ref this repository has for that branch, such as
    /// `refs/remotes/origin/feat/x`, when it exists: where the remote branch
    /// was at the last fetch. A force push with lease expects it there, and
    /// [`Repo::remote_only_commits`] compares with it. `None` when the
    /// remote branch was never fetched (or does not exist): a lease then
    /// expects the remote to have no such branch.
    pub tracking: Option<String>,
    /// The branch has no upstream and the push makes this its upstream.
    pub sets_upstream: bool,
    /// The SHA `tracking` points to.
    pub(crate) tracking_sha: Option<String>,
}

/// A branch's upstream as configured: the remote, the branch's ref on the
/// remote, and the remote-tracking ref here.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct UpstreamRef {
    pub remote: String,
    pub remote_ref: String,
    pub tracking: String,
}

/// The most bytes read where git prints a few names.
const MAX_LINES: usize = 1 << 20;

impl Repo {
    /// The base (default) branch: `origin/HEAD`, else `main` or `master` on
    /// origin, else locally. Each of the two lookups may take `timeout`.
    pub(crate) fn base_branch(&self, timeout: Duration) -> Result<Option<Base>> {
        let read = || self.read_at_most(MAX_LINES).timeout(timeout);
        let out = read().args(["symbolic-ref", "--quiet", "refs/remotes/origin/HEAD"]).output()?;
        let full = match out.status.code() {
            // A damaged one is as good as none: the names below are looked for.
            Some(code) if code != 0 && !out.truncated => None,
            _ => out.line_if_any()?,
        };
        if let Some(full) = full
            && let Some(name) = full.strip_prefix("refs/remotes/origin/")
        {
            return Ok(Some(Base { name: name.to_string(), rev: full.clone() }));
        }
        let candidates = ["refs/remotes/origin/main", "refs/remotes/origin/master", "refs/heads/main", "refs/heads/master"];
        let out = read().arg("for-each-ref").arg("--format=%(refname)").args(candidates).run()?;
        let found: HashSet<String> = String::from_utf8_lossy(&out).lines().map(String::from).collect();
        Ok(candidates.iter().find(|c| found.contains(**c)).map(|c| Base { name: c.rsplit('/').next().unwrap_or(c).to_string(), rev: c.to_string() }))
    }

    /// Whether there is any remote ([`branches`](Repo::branches) reads every
    /// branch to tell); false when git cannot say.
    pub fn has_remote(&self) -> bool {
        self.read_at_most(MAX_LINES).timeout(self.read_timeout.min(HINT_TIMEOUT)).arg("remote").run().is_ok_and(|out| !out.is_empty())
    }

    /// Local and remote branches with their state. `now` is the current time
    /// in seconds since the Unix epoch, for staleness.
    pub fn branches(&self, now: i64) -> Result<Branches> {
        let base = self.base_branch(self.read_timeout)?;
        let (local, remote, urls, merged) = std::thread::scope(|s| {
            let remote = s.spawn(|| self.read().args(["for-each-ref", REMOTE_FORMAT, "refs/remotes"]).run());
            let urls = s.spawn(|| self.read().args(["config", "-z", "--get-regexp", r"^remote\..*\.url$"]).output());
            let merged = s.spawn(|| match &base {
                Some(b) => self.read().args(["for-each-ref", "--format=%(refname)", &format!("--merged={}", b.rev), "refs/heads"]).run(),
                None => Ok(Vec::new()),
            });
            let local = self.read().args(["for-each-ref", LOCAL_FORMAT, "refs/heads"]).run();
            (local, remote.join(), urls.join(), merged.join())
        });
        let panicked = || Error::Other("A git reader thread panicked".into());
        let merged: HashSet<String> = String::from_utf8_lossy(&merged.map_err(|_| panicked())??).lines().map(String::from).collect();
        let urls = parse_remote_urls(urls.map_err(|_| panicked())??.if_any()?.unwrap_or_default())?;
        let base_name = base.map(|b| b.name);
        Ok(Branches {
            local: parse_local(&local?, &merged, base_name.as_deref(), now)?,
            remotes: parse_remotes(&remote.map_err(|_| panicked())??, urls)?,
            base: base_name,
        })
    }

    /// The configured upstream of a local branch.
    pub(crate) fn upstream_of(&self, branch: &str) -> Result<Option<UpstreamRef>> {
        let full = format!("refs/heads/{branch}");
        let out = self
            .read()
            .args(["for-each-ref", "--format=%(refname)%00%(upstream:remotename)%00%(upstream:remoteref)%00%(upstream)%00", &full])
            .run()?;
        Ok(records(&out, 4)?.into_iter().find(|r| r[0] == full && !r[1].is_empty() && !r[2].is_empty()).map(|r| UpstreamRef {
            remote: r[1].clone(),
            remote_ref: r[2].clone(),
            tracking: r[3].clone(),
        }))
    }

    /// The remote to push a branch without an upstream to: `origin`, else
    /// the first remote.
    pub(crate) fn default_remote(&self) -> Result<String> {
        let out = self.read().arg("remote").run()?;
        let text = String::from_utf8_lossy(&out);
        let names: Vec<&str> = text.lines().collect();
        names
            .iter()
            .find(|n| **n == "origin")
            .or(names.first())
            .map(|n| n.to_string())
            .ok_or_else(|| Error::Other("This repository has no remote to push to".into()))
    }

    /// Where [`Repo::push_branch`] writes `branch`, and what this repository
    /// knows of that remote branch. The upstream when it is a branch on a
    /// remote; else (no upstream, or an upstream that is another local
    /// branch) a branch of the same name on `origin`, or the only remote.
    pub fn push_target(&self, branch: &str) -> Result<PushTarget> {
        check_rev(branch)?;
        let (remote, dst, tracking, sets_upstream) = match self.upstream_of(branch)? {
            Some(up) if up.remote != "." && up.remote_ref.starts_with("refs/heads/") => (up.remote, up.remote_ref, up.tracking, false),
            up => {
                let remote = self.default_remote()?;
                let tracking = format!("refs/remotes/{remote}/{branch}");
                // A local upstream stays: the user set it on purpose.
                (remote, format!("refs/heads/{branch}"), tracking, up.is_none())
            }
        };
        // The remote-tracking branch may not exist: never fetched, or gone.
        let sha = if tracking.is_empty() {
            None
        } else {
            let out = self.read().args(["rev-parse", "--quiet", "--verify", "--end-of-options", &format!("{tracking}^{{commit}}")]).output()?;
            out.line_if_any()?
        };
        Ok(PushTarget {
            branch: dst.strip_prefix("refs/heads/").unwrap_or(&dst).to_string(),
            remote,
            tracking: sha.as_ref().map(|_| tracking),
            sets_upstream,
            tracking_sha: sha,
        })
    }

    /// The current branch's name, if HEAD is on one.
    pub(crate) fn current_branch(&self) -> Result<Option<String>> {
        self.read().args(["symbolic-ref", "--quiet", "--short", "HEAD"]).output()?.line_if_any()
    }

    /// Switches to a local branch.
    pub fn checkout(&self, branch: &str) -> Result<()> {
        check_rev(branch)?;
        self.write().args(["switch", "--quiet", "--no-guess", branch]).run().map(drop)
    }

    /// Creates a local branch named like `remote_branch` that tracks it, and
    /// switches to it.
    pub fn checkout_remote(&self, remote: &str, branch: &str) -> Result<()> {
        check_rev(remote)?;
        self.check_branch_name(branch)?;
        let start = format!("refs/remotes/{remote}/{branch}");
        self.write().args(["switch", "--quiet", "--create", branch, "--track", &start]).run().map(drop)
    }

    /// Creates a branch at `start` (a branch, tag or SHA; HEAD when `None`),
    /// and switches to it when `checkout` is set.
    pub fn create_branch(&self, name: &str, start: Option<&str>, checkout: bool) -> Result<()> {
        self.check_branch_name(name)?;
        if let Some(start) = start {
            check_rev(start)?;
        }
        let git = if checkout { self.write().args(["switch", "--quiet", "--no-track", "--create", name]) } else { self.write().args(["branch", "--no-track", name]) };
        git.args(start).run().map(drop)
    }

    /// Renames a local branch; its upstream setting follows.
    pub fn rename_branch(&self, old: &str, new: &str) -> Result<()> {
        check_rev(old)?;
        self.check_branch_name(new)?;
        self.write().args(["branch", "--move", old, new]).run().map(drop)
    }

    /// Deletes a local branch. Without `force`, git refuses a branch that is
    /// not merged ([`Error::Rejected`]); check [`Repo::unique_commits`] and
    /// ask before forcing.
    pub fn delete_branch(&self, branch: &str, force: bool) -> Result<()> {
        check_rev(branch)?;
        self.write().args(["branch", if force { "-D" } else { "-d" }, branch]).run().map(drop)
    }

    /// How many commits deleting `branch` would lose, for the confirmation.
    pub fn unique_commits(&self, branch: &str) -> Result<UniqueCommits> {
        check_rev(branch)?;
        let full = format!("refs/heads/{branch}");
        // --exclude takes names relative to refs/heads/ (or refs/remotes/)
        // and applies to the next --branches (or --remotes) only.
        let count = |excluded_remote: Option<&str>| -> Result<u32> {
            let mut git = self.read().args(["rev-list", "--count", &full, "--not", &format!("--exclude={branch}"), "--branches"]);
            if let Some(remote) = excluded_remote {
                git = git.arg(format!("--exclude={remote}"));
            }
            let out = git.args(["--remotes", "--tags", "--"]).run()?;
            Ok(String::from_utf8_lossy(&out).trim().parse().unwrap_or(0))
        };
        let local_only = count(None)?;
        let upstream = self.upstream_of(branch)?;
        let with_upstream = match upstream.as_ref().and_then(|u| u.tracking.strip_prefix("refs/remotes/")) {
            Some(tracking) => count(Some(tracking))?,
            None => local_only,
        };
        Ok(UniqueCommits { local_only, with_upstream })
    }

    /// Deletes a branch on a remote (`git push <remote> --delete`).
    pub fn delete_remote_branch(&self, remote: &str, branch: &str) -> Result<()> {
        check_rev(remote)?;
        check_rev(branch)?;
        self.network().args(["push", "--quiet", remote, "--delete", &format!("refs/heads/{branch}")]).run().map(drop)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn url(s: &str) -> Option<String> {
        parse_remote_url(s).map(|u| u.display())
    }

    #[test]
    fn remote_urls() {
        let want = Some("github.com/nyx-term/nyx".to_string());
        assert_eq!(url("https://github.com/nyx-term/nyx.git"), want);
        assert_eq!(url("https://github.com/nyx-term/nyx"), want);
        assert_eq!(url("https://user:token@GitHub.com/nyx-term/nyx.git/"), want);
        assert_eq!(url("git@github.com:nyx-term/nyx.git"), want);
        assert_eq!(url("github.com:nyx-term/nyx"), want);
        assert_eq!(url("ssh://git@github.com/nyx-term/nyx.git"), want);
        assert_eq!(url("ssh://git@github.com:22/nyx-term/nyx.git"), want);
        assert_eq!(url("git://github.com/nyx-term/nyx"), want);
        assert_eq!(url("https://gitlab.com/group/sub/project.git"), Some("gitlab.com/group/sub/project".into()));
        assert_eq!(url("ssh://[::1]:2222/a/b"), Some("::1/a/b".into()));
        for local in ["/srv/git/nyx.git", "../nyx", "file:///srv/git/a/b.git", "https://github.com/onlyowner"] {
            assert_eq!(url(local), None, "{local}");
        }
        assert_eq!(parse_remote_url("git@github.com:nyx-term/nyx.git"), Some(RemoteUrl { host: "github.com".into(), owner: "nyx-term".into(), repo: "nyx".into() }));
    }

    #[test]
    fn track_field() {
        let t = |s: &str| {
            let u = parse_track(s, "origin/x".into());
            (u.ahead, u.behind, u.gone)
        };
        assert_eq!(t("ahead 2, behind 1"), (2, 1, false));
        assert_eq!(t("ahead 3"), (3, 0, false));
        assert_eq!(t("behind 8"), (0, 8, false));
        assert_eq!(t("gone"), (0, 0, true));
        assert_eq!(t(""), (0, 0, false));
    }

    const DAY: i64 = 86_400;
    const NOW: i64 = 1_800_000_000;

    fn local_record(name: &str, head: bool, upstream: &str, track: &str, time: i64, subject: &str) -> String {
        // The upstream's remote and ref, as git prints them for these names.
        let (remote, rref) = match upstream.split_once('/') {
            _ if upstream.is_empty() => (String::new(), String::new()),
            Some((remote, branch)) => (remote.to_string(), format!("refs/heads/{branch}")),
            None => (".".to_string(), format!("refs/heads/{upstream}")),
        };
        format!("refs/heads/{name}\0{:040}\0{}\0{upstream}\0{track}\0{time}\0{subject}\0{remote}\0{rref}\0\n", 0, if head { "*" } else { " " })
    }

    #[test]
    fn local_branches_sorted_and_flagged() {
        let out = [
            local_record("main", false, "origin/main", "", NOW - DAY, "Release 0.14.2"),
            local_record("spike/metal-direct", false, "", "", NOW - 120 * DAY, "WIP: draw glyphs"),
            local_record("fix/scrollback-clamp", false, "origin/fix/scrollback-clamp", "gone", NOW - 2 * DAY, "Clamp scrollback"),
            local_record("feat/history-palette", true, "origin/feat/history-palette", "ahead 2, behind 1", NOW - 200 * DAY, "Rank history"),
            local_record("perf/glyph-atlas", false, "origin/perf/glyph-atlas", "ahead 1, behind 8", NOW - 2 * DAY, "Upload atlas"),
            local_record("fix/csv", false, "", "", NOW - DAY / 2, "Pin CSV columns"),
            local_record("feat/on-main", false, "main", "ahead 1", NOW - 3 * DAY, "Tracks local main"),
        ]
        .concat();
        let merged: HashSet<String> = ["refs/heads/main", "refs/heads/fix/scrollback-clamp"].map(String::from).into();
        let branches = parse_local(out.as_bytes(), &merged, Some("main"), NOW).unwrap();
        let names: Vec<&str> = branches.iter().map(|b| b.name.as_str()).collect();
        assert_eq!(names, ["feat/history-palette", "fix/csv", "main", "perf/glyph-atlas", "feat/on-main", "fix/scrollback-clamp", "spike/metal-direct"]);
        let cur = &branches[0];
        assert!(cur.current && !cur.stale, "the current branch is never stale");
        assert_eq!(cur.upstream, Some(Upstream { name: "origin/feat/history-palette".into(), ahead: 2, behind: 1, gone: false }));
        assert_eq!((cur.upstream_remote.as_deref(), cur.upstream_branch.as_deref()), (Some("origin"), Some("feat/history-palette")));
        assert_eq!((branches[1].upstream_remote.as_deref(), branches[1].upstream_branch.as_deref()), (None, None), "no upstream");
        let on_main = &branches[4];
        assert_eq!(on_main.upstream.as_ref().map(|u| u.name.as_str()), Some("main"));
        assert_eq!((on_main.upstream_remote.as_deref(), on_main.upstream_branch.as_deref()), (None, None), "a local upstream is on no remote");
        let main = &branches[2];
        assert!(!main.merged, "the base is not merged into itself");
        assert_eq!(main.subject, "Release 0.14.2");
        let clamp = &branches[5];
        assert!(clamp.merged && !clamp.stale && clamp.upstream.as_ref().unwrap().gone);
        let spike = &branches[6];
        assert!(spike.stale && !spike.merged && spike.upstream.is_none());
    }

    #[test]
    fn remotes_grouped() {
        let urls = parse_remote_urls(b"remote.origin.url\ngit@github.com:nyx-term/nyx.git\0remote.my.fork.url\nhttps://github.com/me/nyx\0remote.local.url\n../elsewhere\0").unwrap();
        assert_eq!(urls.len(), 3);
        let rec = |name: &str, time: i64, symref: &str| format!("refs/remotes/{name}\0{:040}\0{time}\0subject of {name}\0{symref}\0\n", 1);
        let out = [
            rec("origin/HEAD", 5, "refs/remotes/origin/main"),
            rec("origin/main", 5, ""),
            rec("origin/feat/x", 9, ""),
            rec("my.fork/topic", 1, ""),
            rec("upstream/main", 3, ""),
        ]
        .concat();
        let remotes = parse_remotes(out.as_bytes(), urls).unwrap();
        let names: Vec<&str> = remotes.iter().map(|r| r.name.as_str()).collect();
        assert_eq!(names, ["origin", "local", "my.fork", "upstream"]);
        let origin = &remotes[0];
        assert_eq!(origin.location.as_ref().map(RemoteUrl::display).as_deref(), Some("github.com/nyx-term/nyx"));
        let branches: Vec<String> = origin.branches.iter().map(RemoteBranch::name).collect();
        assert_eq!(branches, ["origin/feat/x", "origin/main"]);
        assert_eq!(remotes[1].location, None);
        assert_eq!(remotes[1].url.as_deref(), Some("../elsewhere"));
        assert_eq!(remotes[2].branches[0].branch, "topic");
        assert_eq!(remotes[3].url, None);
        assert_eq!(remotes[3].branches[0].subject, "subject of upstream/main");
    }
}
