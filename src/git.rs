//! Status line facts about a shell (its directory, git branch and changed
//! file count, and the job in its foreground), gathered on a worker thread
//! so the UI never waits for git.

use std::collections::HashMap;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::Arc;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Minimum time between two git status queries for one pane.
const GIT_INTERVAL: Duration = Duration::from_secs(1);

/// What the background worker found out about a shell.
#[derive(Clone, Debug, Default)]
pub struct GitInfo {
    pub cwd: Option<PathBuf>,
    pub branch: Option<String>,
    pub changed: usize,
    /// Name of the foreground job, when it is not the shell itself.
    pub process: Option<String>,
    /// When a program on another machine was seen in the foreground
    /// ([`foreground_remote`]); not part of what is shown, so two infos
    /// that differ only in it are equal.
    pub remote_at: Option<Instant>,
    /// The changed files, relative to the repository's root (an untracked
    /// directory ends in `/`), for the sidebar. `None` when there are too
    /// many to be worth it.
    pub files: Option<Arc<Vec<(String, Change)>>>,
}

impl PartialEq for GitInfo {
    fn eq(&self, other: &Self) -> bool {
        self.cwd == other.cwd
            && self.branch == other.branch
            && self.changed == other.changed
            && self.process == other.process
            && self.files == other.files
    }
}

/// How a file differs from the last commit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Change {
    Modified,
    Added,
    Deleted,
    Untracked,
}

/// Most changed files kept for the sidebar.
const MAX_FILES: usize = 5_000;

pub struct GitRequest {
    pub pane: u64,
    pub pid: u32,
}

/// Working directory of process `pid` (the pane's shell). A few system
/// calls; cheap enough to call on the UI thread.
pub fn shell_cwd(pid: u32) -> Option<PathBuf> {
    nyx_pty::process_cwd(i32::try_from(pid).ok()?)
}

/// Name of the process group in the foreground of shell `pid`'s terminal,
/// unless that is the shell (at its prompt). The group's leader may have
/// exited while the rest runs on (`cat big | less` once `cat` is done): the
/// name is then another member's, and empty if none can be named, which
/// still counts as a job.
pub fn foreground_job(pid: u32) -> Option<String> {
    let pid = i32::try_from(pid).ok()?;
    let pgrp = nyx_pty::terminal_pgrp(pid)?;
    if pgrp == pid || pgrp <= 0 {
        return None;
    }
    Some(nyx_pty::group_name(pgrp).unwrap_or_default())
}

/// Whether a program on another machine (or in a container) runs in the
/// foreground of shell `pid`'s terminal: any member of the foreground
/// process group, so `ssh` run by a script counts too. Read from each
/// member's arguments (`docker build` is local, `docker exec` is not); by
/// name alone when they cannot be read (another user's process).
pub fn foreground_remote(pid: u32) -> bool {
    let Ok(pid) = i32::try_from(pid) else {
        return false;
    };
    let Some(pgrp) = nyx_pty::terminal_pgrp(pid).filter(|&g| g != pid && g > 0) else {
        return false;
    };
    nyx_pty::group_pids(pgrp).into_iter().filter(|&p| p != pid).any(|p| match nyx_pty::process_args(p) {
        Some(args) if !args.is_empty() => crate::paths::is_remote(&args),
        _ => nyx_pty::process_name(p).is_some_and(|name| crate::paths::is_remote_name(&name)),
    })
}

/// The records of `git status --porcelain=v1 -z -b`: the branch header (if
/// any) and the entries as (XY, path). Names are never quoted with `-z`; a
/// rename or copy is followed by a record holding the old name.
fn status_records(out: &str) -> (Option<&str>, Vec<(&str, &str)>) {
    let mut records = out.split('\0').filter(|r| !r.is_empty());
    let mut head = None;
    let mut entries = Vec::new();
    while let Some(r) = records.next() {
        if let Some(h) = r.strip_prefix("## ").filter(|_| head.is_none() && entries.is_empty()) {
            head = Some(h);
            continue;
        }
        let (Some(xy), Some(path)) = (r.get(..2), r.get(3..)) else {
            continue;
        };
        if xy.contains('R') || xy.contains('C') {
            records.next();
        }
        entries.push((xy, path));
    }
    (head, entries)
}

/// Branch name and number of changed files from
/// `git status --porcelain=v1 -z -b`.
fn parse_git_status(out: &str) -> (Option<String>, usize) {
    let (head, entries) = status_records(out);
    let branch = head.map(|head| {
        let head = head
            .strip_prefix("No commits yet on ")
            .or_else(|| head.strip_prefix("Initial commit on "))
            .unwrap_or(head);
        let end = head
            .find("...")
            .or_else(|| head.find(' '))
            .unwrap_or(head.len());
        head[..end].to_string()
    });
    (branch, entries.len())
}

/// The changed files listed by `git status --porcelain=v1 -z`, at most
/// `MAX_FILES`.
pub(crate) fn changed_files(out: &str) -> Option<Arc<Vec<(String, Change)>>> {
    let (_, entries) = status_records(out);
    if entries.len() > MAX_FILES {
        return None;
    }
    let files = entries
        .into_iter()
        .map(|(xy, path)| {
            let change = match xy {
                "??" => Change::Untracked,
                _ if xy.contains('A') => Change::Added,
                _ if xy.contains('D') => Change::Deleted,
                _ => Change::Modified,
            };
            (path.to_string(), change)
        })
        .collect();
    Some(Arc::new(files))
}

/// How the worker runs git. `Settings::default()` is what NyX uses; tests
/// point `git` at a stand-in.
#[derive(Clone, Debug)]
struct Settings {
    git: PathBuf,
    /// A git run taking longer is killed, and git is paused for that
    /// directory (`backoff`).
    timeout: Duration,
    /// Runs at a time, so a hung one cannot hold up the other panes.
    max_running: usize,
    /// A run taking longer than this stops listing untracked files for the
    /// pane's directory, the costly part of `git status` in big trees.
    slow: Duration,
    /// Extra environment for git; empty in NyX, tests keep the user's own
    /// git config out of their scratch repositories with it.
    env: Vec<(String, String)>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            git: PathBuf::from("git"),
            timeout: Duration::from_secs(2),
            max_running: 4,
            slow: Duration::from_millis(500),
            env: Vec::new(),
        }
    }
}

/// How long git is paused for a directory after its `failures`-th timeout
/// in a row: 5 s, doubling, at most 5 minutes.
fn backoff(failures: u32) -> Duration {
    Duration::from_secs(5)
        .saturating_mul(1 << failures.saturating_sub(1).min(6))
        .min(Duration::from_secs(300))
}

/// What the worker remembers about one pane.
#[derive(Default)]
struct PaneState {
    last_run: Option<Instant>,
    /// Branch and count last found, and where; shown while git is paused or
    /// timed out in that same directory.
    last_good: Option<(PathBuf, Option<String>, usize)>,
    /// Directory where git timed out, how often in a row, and until when it
    /// is not run there.
    paused: Option<(PathBuf, u32, Instant)>,
    /// Directory where git status was slow: untracked files are skipped.
    slow: Option<PathBuf>,
}

/// How a git query ended. `Done` carries the branch and changed file count,
/// or `None` when there is no repository to report on.
enum Outcome {
    Done(Option<(Option<String>, usize)>, Duration, Option<Arc<Vec<(String, Change)>>>),
    Failed,
    TimedOut,
}

enum Msg {
    Request(GitRequest),
    Finished { run: u64, outcome: Outcome },
    Closed,
}

struct Running {
    run: u64,
    pane: u64,
    cwd: PathBuf,
    process: Option<String>,
    remote_at: Option<Instant>,
    untracked: bool,
    /// After this the worker stops waiting for the run (stuck in the kernel,
    /// say) and answers without it.
    give_up: Instant,
}

/// Runs git queries off the UI thread, at most once per `GIT_INTERVAL` per
/// pane: a request arriving sooner waits here, never on the UI thread.
/// Every request gets an answer. git runs on threads of its own, a few at a
/// time, and is killed after a timeout; a directory where it timed out is
/// left alone for a while, and one on a network file system is never
/// queried. `send` delivers a result and returns false once nobody listens
/// anymore.
pub fn worker(requests: mpsc::Receiver<GitRequest>, send: impl Fn(u64, GitInfo) -> bool) {
    run_worker(requests, send, Settings::default());
}

fn run_worker(requests: mpsc::Receiver<GitRequest>, send: impl Fn(u64, GitInfo) -> bool, settings: Settings) {
    let (tx, rx) = mpsc::channel::<Msg>();
    {
        let tx = tx.clone();
        let forward = std::thread::Builder::new()
            .name("nyx-git-requests".into())
            .spawn(move || {
                for req in requests {
                    if tx.send(Msg::Request(req)).is_err() {
                        return;
                    }
                }
                let _ = tx.send(Msg::Closed);
            });
        if forward.is_err() {
            return;
        }
    }
    let mut panes: HashMap<u64, PaneState> = HashMap::new();
    let mut queue: Vec<(Instant, GitRequest)> = Vec::new();
    let mut running: Vec<Running> = Vec::new();
    let mut next_run = 0u64;
    let verdicts = std::sync::Arc::new(Verdicts::default());
    loop {
        let wake = queue
            .iter()
            .filter(|(_, q)| !running.iter().any(|r| r.pane == q.pane))
            .map(|(due, _)| *due)
            .chain(running.iter().map(|r| r.give_up))
            .min();
        let msg = match wake {
            None => rx.recv().ok(),
            Some(at) => match rx.recv_timeout(at.saturating_duration_since(Instant::now())) {
                Ok(msg) => Some(msg),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };
        let now = Instant::now();
        match msg {
            Some(Msg::Closed) => return,
            Some(Msg::Request(req)) => {
                if !queue.iter().any(|(_, q)| q.pane == req.pane) {
                    let state = panes.entry(req.pane).or_default();
                    let due = state.last_run.map_or(now, |at| (at + GIT_INTERVAL).max(now));
                    queue.push((due, req));
                }
            }
            Some(Msg::Finished { run, outcome }) => {
                if let Some(i) = running.iter().position(|r| r.run == run) {
                    let r = running.swap_remove(i);
                    let info = finish(panes.entry(r.pane).or_default(), &r, outcome, &settings);
                    if !send(r.pane, info) {
                        return;
                    }
                }
            }
            None => {}
        }

        // Runs that neither finished nor were killed in time are answered
        // without git; their threads end on their own, if ever.
        let now = Instant::now();
        let (late, on_time): (Vec<_>, Vec<_>) = running.drain(..).partition(|r| r.give_up <= now);
        running = on_time;
        for r in late {
            let info = finish(panes.entry(r.pane).or_default(), &r, Outcome::TimedOut, &settings);
            if !send(r.pane, info) {
                return;
            }
        }

        // Forget panes not heard of in a while (closed ones).
        panes.retain(|pane, s| {
            queue.iter().any(|(_, q)| q.pane == *pane)
                || running.iter().any(|r| r.pane == *pane)
                || s.last_run.is_some_and(|at| now.duration_since(at) < Duration::from_secs(600))
        });

        let mut i = 0;
        while i < queue.len() {
            let (due, ref req) = queue[i];
            if due > now || running.iter().any(|r| r.pane == req.pane) {
                i += 1;
                continue;
            }
            let pid = req.pid;
            let pane = req.pane;
            let state = panes.entry(pane).or_default();
            let process = foreground_job(pid);
            let remote_at = (process.is_some() && foreground_remote(pid)).then_some(now);
            let cwd = shell_cwd(pid);
            let paused = matches!((&cwd, &state.paused), (Some(c), Some((p, _, until))) if c == p && *until > now);
            let skip = cwd.as_deref().is_none_or(|c| paused || !is_local(c));
            if skip {
                // Answered here, without git: no slot needed.
                queue.remove(i);
                state.last_run = Some(now);
                let (branch, changed) = match (&cwd, &state.last_good) {
                    (Some(c), Some((d, b, n))) if paused && c == d => (b.clone(), *n),
                    _ => (None, 0),
                };
                if !send(pane, GitInfo { cwd, branch, changed, process, remote_at, files: None }) {
                    return;
                }
                continue;
            }
            if running.len() >= settings.max_running {
                i += 1;
                continue;
            }
            queue.remove(i);
            let cwd = cwd.unwrap_or_default();
            state.last_run = Some(now);
            let untracked = state.slow.as_ref() != Some(&cwd);
            let run = next_run;
            next_run += 1;
            let tx = tx.clone();
            let (run_settings, dir, verdicts) = (settings.clone(), cwd.clone(), verdicts.clone());
            let started = std::thread::Builder::new().name("nyx-git-run".into()).spawn(move || {
                let outcome = git_query(&run_settings, &dir, untracked, &verdicts);
                let _ = tx.send(Msg::Finished { run, outcome });
            });
            let r = Running {
                run,
                pane,
                cwd,
                process,
                remote_at,
                untracked,
                give_up: now + settings.timeout + Duration::from_secs(1),
            };
            if started.is_err() {
                let info = finish(state, &r, Outcome::Failed, &settings);
                if !send(pane, info) {
                    return;
                }
            } else {
                running.push(r);
            }
        }
    }
}

/// The answer for a finished (or abandoned) run, updating the pane's state.
fn finish(state: &mut PaneState, r: &Running, outcome: Outcome, settings: &Settings) -> GitInfo {
    let mut info = GitInfo {
        cwd: Some(r.cwd.clone()),
        branch: None,
        changed: 0,
        process: r.process.clone(),
        remote_at: r.remote_at,
        files: None,
    };
    match outcome {
        Outcome::Done(out, took, files) => {
            info.files = files;
            state.paused = None;
            if r.untracked && took > settings.slow {
                state.slow = Some(r.cwd.clone());
            } else if state.slow.as_ref() != Some(&r.cwd) {
                state.slow = None;
            }
            if let Some(found) = out {
                (info.branch, info.changed) = found;
            }
            state.last_good = Some((r.cwd.clone(), info.branch.clone(), info.changed));
        }
        Outcome::Failed => {}
        Outcome::TimedOut => {
            let failures = match &state.paused {
                Some((dir, n, _)) if *dir == r.cwd => n + 1,
                _ => 1,
            };
            state.paused = Some((r.cwd.clone(), failures, Instant::now() + backoff(failures)));
            // Next time, at least skip the untracked files.
            state.slow = Some(r.cwd.clone());
            if let Some((dir, branch, changed)) = &state.last_good
                && *dir == r.cwd
            {
                info.branch = branch.clone();
                info.changed = *changed;
            }
        }
    }
    info
}

/// Branch and changed file count for `dir`, all git runs together killed
/// after the timeout. `Done(None)` when `dir` is not in a repository.
///
/// The directory is wherever the shell went, so its repository may be one
/// the user never vetted (an unpacked archive, a USB stick). That
/// repository's own config can name programs that `git status` runs on its
/// own: an fsmonitor hook, or a clean filter for a file whose stat changed.
/// So its config is read first (which runs nothing), and status runs only
/// when the repository sets none of those; otherwise only the branch is
/// shown, read from `HEAD`.
fn git_query(settings: &Settings, dir: &Path, untracked: bool, verdicts: &Verdicts) -> Outcome {
    let start = Instant::now();
    let deadline = start + settings.timeout;
    let repo = match verdicts.get(dir) {
        Some(repo) => repo,
        None => match check_repo(settings, dir, deadline) {
            Ok(verdict) => verdicts.put(dir, verdict),
            Err(outcome) => return outcome,
        },
    };
    match repo {
        Repo::None => Outcome::Done(None, start.elapsed(), None),
        Repo::Unsafe(git_dir) => Outcome::Done(Some((head_branch(&git_dir), 0)), start.elapsed(), None),
        Repo::Safe => {
            let mut cmd = git_command(settings, dir);
            cmd.args([
                // Belt and braces: the checks above already keep these out.
                "-c",
                "core.fsmonitor=false",
                "-c",
                "core.hooksPath=/dev/null",
                "status",
                "--porcelain=v1",
                // Names as they are, NUL-separated, for the sidebar.
                "-z",
                "-b",
                "--ignore-submodules=dirty",
                if untracked { "--untracked-files=normal" } else { "--untracked-files=no" },
            ]);
            match run(cmd, deadline) {
                Run::Exited(true, out) => {
                    let out = String::from_utf8_lossy(&out);
                    Outcome::Done(Some(parse_git_status(&out)), start.elapsed(), changed_files(&out))
                }
                Run::Exited(false, _) => Outcome::Done(None, start.elapsed(), None),
                Run::Failed => Outcome::Failed,
                Run::TimedOut => Outcome::TimedOut,
            }
        }
    }
}

/// git in `dir`, with what every run here needs. Discovery does not take a
/// directory laid out as a bare repository (`HEAD`, `objects/`, `refs/` and
/// a `config` that may set `core.worktree`), and git never fetches objects
/// missing from a partial clone: that runs the remote's `uploadpack`
/// command, which the repository's config chooses.
fn git_command(settings: &Settings, dir: &Path) -> Command {
    let mut cmd = Command::new(&settings.git);
    cmd.env("GIT_NO_LAZY_FETCH", "1")
        .envs(settings.env.iter().map(|(k, v)| (k, v)))
        .args(["--no-optional-locks", "-c", "safe.bareRepository=explicit", "-C"])
        .arg(dir);
    cmd
}

/// How a git run ended: whether it succeeded, and its output.
enum Run {
    Exited(bool, Vec<u8>),
    Failed,
    TimedOut,
}

/// Runs `cmd`, killed if not done by `deadline`.
fn run(mut cmd: Command, deadline: Instant) -> Run {
    cmd.stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        // Its own process group, so a timeout kills whatever git started.
        .process_group(0);
    // git keeps the descriptors it inherits: none may be half made by a
    // PTY being opened at this moment.
    let child = {
        let _guard = nyx_pty::spawn_lock();
        cmd.spawn()
    };
    let Ok(mut child) = child else {
        return Run::Failed;
    };
    let (tx, rx) = mpsc::channel();
    if let Some(mut stdout) = child.stdout.take() {
        let reader = std::thread::Builder::new().name("nyx-git-read".into()).spawn(move || {
            let mut out = Vec::new();
            let _ = stdout.read_to_end(&mut out);
            let _ = tx.send(out);
        });
        if reader.is_err() {
            kill(child);
            return Run::Failed;
        }
    }
    let Ok(out) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) else {
        kill(child);
        return Run::TimedOut;
    };
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Run::Exited(status.success(), out),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            Ok(None) => {
                kill(child);
                return Run::TimedOut;
            }
            Err(_) => return Run::Failed,
        }
    }
}

/// What the check of a directory's repository found.
#[derive(Clone, Debug, PartialEq)]
enum Repo {
    /// Not in a repository (or git could not say where it is).
    None,
    /// `git status` may run.
    Safe,
    /// The repository's own config names programs `git status` would run;
    /// its git directory, to read the branch from.
    Unsafe(PathBuf),
}

/// How long a check is trusted even when none of the files it watches
/// changed; covers what they miss (a conditional include, a change to the
/// user's own config).
const VERDICT_TTL: Duration = Duration::from_secs(30);

/// Enough of a file's metadata to tell that it changed, or `None` when it
/// is not there.
type Stamp = Option<(u64, u64, i64, i64, i64, i64, u64)>;

fn stamp(path: &Path) -> Stamp {
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(path).ok()?;
    Some((m.dev(), m.ino(), m.mtime(), m.mtime_nsec(), m.ctime(), m.ctime_nsec(), m.size()))
}

/// A check of one directory, and the files whose change makes it stale.
struct Verdict {
    repo: Repo,
    stamps: Vec<(PathBuf, Stamp)>,
    at: Instant,
}

/// Checks by directory. Each costs two git runs, so it is redone only when
/// a file it depends on changes, or after `VERDICT_TTL`; otherwise the
/// check is a few `stat` calls.
#[derive(Default)]
struct Verdicts(std::sync::Mutex<HashMap<PathBuf, Verdict>>);

impl Verdicts {
    fn get(&self, dir: &Path) -> Option<Repo> {
        let (repo, stamps) = {
            let map = self.0.lock().ok()?;
            let v = map.get(dir)?;
            if v.at.elapsed() >= VERDICT_TTL {
                return None;
            }
            (v.repo.clone(), v.stamps.clone())
        };
        stamps.iter().all(|(path, s)| stamp(path) == *s).then_some(repo)
    }

    fn put(&self, dir: &Path, verdict: Verdict) -> Repo {
        let repo = verdict.repo.clone();
        if let Ok(mut map) = self.0.lock() {
            map.retain(|_, v| v.at.elapsed() < VERDICT_TTL);
            map.insert(dir.to_path_buf(), verdict);
        }
        repo
    }
}

/// Finds `dir`'s repository and whether its config is safe for `git
/// status`. Neither git run here starts other programs. Fails closed: a
/// config that cannot be read or understood makes the repository unsafe.
fn check_repo(settings: &Settings, dir: &Path, deadline: Instant) -> Result<Verdict, Outcome> {
    let at = Instant::now();
    // A repository appearing in `dir` or above, or a `.git` file pointing
    // elsewhere, changes one of these. (Bare layouts are not discovered.)
    let mut stamps: Vec<(PathBuf, Stamp)> =
        dir.ancestors().map(|d| d.join(".git")).map(|p| (p.clone(), stamp(&p))).collect();
    let mut cmd = git_command(settings, dir);
    cmd.args(["rev-parse", "--path-format=absolute", "--git-dir", "--git-common-dir"]);
    let out = match run(cmd, deadline) {
        Run::Exited(true, out) => out,
        Run::Exited(false, _) => return Ok(Verdict { repo: Repo::None, stamps, at }),
        Run::Failed => return Err(Outcome::Failed),
        Run::TimedOut => return Err(Outcome::TimedOut),
    };
    let out = String::from_utf8_lossy(&out);
    let mut lines = out.lines();
    let (Some(git_dir), Some(common_dir), None) = (lines.next(), lines.next(), lines.next()) else {
        return Ok(Verdict { repo: Repo::None, stamps, at });
    };
    let (git_dir, common_dir) = (PathBuf::from(git_dir), PathBuf::from(common_dir));
    for d in [&git_dir, &common_dir] {
        for name in ["config", "config.worktree", "HEAD"] {
            let path = d.join(name);
            stamps.push((path.clone(), stamp(&path)));
        }
    }
    let mut cmd = git_command(settings, dir);
    cmd.args(["config", "--list", "--show-scope", "--show-origin", "--includes", "-z"]);
    let entries = match run(cmd, deadline) {
        Run::Exited(true, out) => parse_config(&out),
        Run::Exited(false, _) => None,
        Run::Failed => return Err(Outcome::Failed),
        Run::TimedOut => return Err(Outcome::TimedOut),
    };
    let safe = entries.as_deref().is_some_and(config_is_safe);
    // Files included from the repository's config. A relative origin is
    // relative to wherever git moved to (the work tree's top, usually):
    // watch each place it could be.
    for e in entries.iter().flatten().filter(|e| repo_scope(&e.scope)) {
        let Some(file) = e.origin.strip_prefix("file:") else { continue };
        let bases = [Some(dir), git_dir.parent(), Some(git_dir.as_path())];
        for path in bases.into_iter().flatten().map(|b| b.join(file)) {
            if !stamps.iter().any(|(p, _)| *p == path) {
                stamps.push((path.clone(), stamp(&path)));
            }
        }
    }
    let repo = if safe { Repo::Safe } else { Repo::Unsafe(git_dir) };
    Ok(Verdict { repo, stamps, at })
}

/// One line of `git config --list --show-scope --show-origin -z`.
#[derive(Debug, PartialEq)]
struct ConfigEntry {
    scope: String,
    origin: String,
    key: String,
    /// `None` for a key given without `=`.
    value: Option<String>,
}

/// Entries of `git config --list --show-scope --show-origin -z`: scope,
/// origin and `key\nvalue` (or a bare `key`), each ended by a NUL. `None`
/// if the output is not in that form.
fn parse_config(out: &[u8]) -> Option<Vec<ConfigEntry>> {
    if out.is_empty() {
        return Some(Vec::new());
    }
    let fields: Vec<&[u8]> = out.strip_suffix(&[0])?.split(|&b| b == 0).collect();
    let (entries, []) = fields.as_chunks::<3>() else {
        return None;
    };
    entries
        .iter()
        .map(|[scope, origin, item]| {
            let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
            let (key, value) = match item.iter().position(|&b| b == b'\n') {
                Some(i) => (text(&item[..i]), Some(text(&item[i + 1..]))),
                None => (text(item), None),
            };
            (!scope.is_empty() && !key.is_empty()).then(|| ConfigEntry { scope: text(scope), origin: text(origin), key, value })
        })
        .collect()
}

/// Whether config of this scope comes from the repository rather than from
/// the user (`global`, `system`) or the command line.
fn repo_scope(scope: &str) -> bool {
    !matches!(scope, "global" | "system" | "command")
}

/// Whether setting `key` to `value` makes `git status` (or a fetch it may
/// start) run a program.
fn runs_program(key: &str, value: Option<&str>) -> bool {
    let key = key.to_ascii_lowercase();
    if key == "core.fsmonitor" {
        // `true` is git's own daemon; anything else not a boolean is a hook.
        let v = value.unwrap_or("").trim().to_ascii_lowercase();
        let boolean = matches!(v.as_str(), "" | "true" | "false" | "yes" | "no" | "on" | "off")
            || v.parse::<i64>().is_ok();
        return !boolean;
    }
    if let Some(rest) = key.strip_prefix("filter.") {
        return [".clean", ".smudge", ".process"].iter().any(|s| rest.len() > s.len() && rest.ends_with(s));
    }
    if let Some(rest) = key.strip_prefix("remote.") {
        return rest.ends_with(".uploadpack");
    }
    false
}

/// The filter commands `git lfs install` writes, accepted in a repository's
/// config so that Git LFS repositories keep their status.
const LFS_FILTERS: [&str; 5] = [
    "git-lfs clean -- %f",
    "git-lfs smudge -- %f",
    "git-lfs smudge --skip -- %f",
    "git-lfs filter-process",
    "git-lfs filter-process --skip",
];

/// Whether no config from the repository makes `git status` run a program,
/// except one the user set the same way in their own config, or Git LFS.
fn config_is_safe(entries: &[ConfigEntry]) -> bool {
    let users = |e: &ConfigEntry| {
        entries.iter().any(|u| {
            matches!(u.scope.as_str(), "global" | "system") && u.key.eq_ignore_ascii_case(&e.key) && u.value == e.value
        })
    };
    entries.iter().filter(|e| repo_scope(&e.scope)).all(|e| {
        !runs_program(&e.key, e.value.as_deref())
            || users(e)
            || (e.key.to_ascii_lowercase().starts_with("filter.")
                && e.value.as_deref().is_some_and(|v| LFS_FILTERS.contains(&v.trim())))
    })
}

/// The branch in `git_dir`'s `HEAD` as `git status -b` names it (`HEAD`
/// when detached), read without git. `None` if `HEAD` is not a plain file
/// of the expected form, as with the reftable backend.
fn head_branch(git_dir: &Path) -> Option<String> {
    let path = git_dir.join("HEAD");
    // Not a FIFO or device, which could block the read.
    if !std::fs::metadata(&path).ok()?.is_file() {
        return None;
    }
    let mut buf = Vec::new();
    std::fs::File::open(&path).ok()?.take(1024).read_to_end(&mut buf).ok()?;
    let head = std::str::from_utf8(&buf).ok()?.trim_end();
    match head.strip_prefix("ref:") {
        Some(target) => {
            let name = target.trim().strip_prefix("refs/heads/")?;
            let bad = name.is_empty() || name == ".invalid" || name.chars().any(char::is_control);
            (!bad).then(|| name.to_string())
        }
        None => (head.len() >= 40 && head.bytes().all(|b| b.is_ascii_hexdigit())).then(|| "HEAD".to_string()),
    }
}

/// Kills git and its process group; reaps it on a thread of its own, since
/// a process stuck on a dead mount may take long to go.
fn kill(mut child: std::process::Child) {
    if let Ok(pid) = i32::try_from(child.id()) {
        // SAFETY: plain system call; the group is the one git leads.
        unsafe { libc::kill(-pid, libc::SIGKILL) };
    }
    let _ = child.kill();
    let _ = std::thread::Builder::new()
        .name("nyx-git-reap".into())
        .spawn(move || {
            let _ = child.wait();
        });
}

/// Whether `dir` is on a local file system. Uses the kernel's cached mount
/// list (`MNT_NOWAIT`), which never waits on a network server; unknown
/// counts as local.
pub fn is_local(dir: &Path) -> bool {
    mounts().is_none_or(|m| local_in(&m, dir))
}

/// The mount point holding `path` and whether it is local, from the
/// kernel's cached mount list (`MNT_NOWAIT`).
pub fn mount_of(path: &Path) -> Option<(PathBuf, bool)> {
    mounts()?
        .into_iter()
        .filter(|(at, _)| path.starts_with(at))
        .max_by_key(|(at, _)| at.as_os_str().len())
}

/// Mount points and whether each is local.
fn mounts() -> Option<Vec<(PathBuf, bool)>> {
    // SAFETY: a null buffer asks only for the number of mounts.
    let n = unsafe { libc::getfsstat(std::ptr::null_mut(), 0, libc::MNT_NOWAIT) };
    if n <= 0 {
        return None;
    }
    // Room for a few mounted meanwhile.
    let mut buf: Vec<libc::statfs> = Vec::with_capacity(n as usize + 8);
    let bytes = i32::try_from(buf.capacity() * std::mem::size_of::<libc::statfs>()).ok()?;
    // SAFETY: `buf` has room for `bytes` bytes; the kernel fills at most
    // that many and returns how many entries it wrote.
    let got = unsafe { libc::getfsstat(buf.as_mut_ptr(), bytes, libc::MNT_NOWAIT) };
    if got <= 0 {
        return None;
    }
    // SAFETY: the first `got` entries were written by the kernel.
    unsafe { buf.set_len(got as usize) };
    Some(
        buf.iter()
            .map(|fs| {
                // SAFETY: f_mntonname is a NUL terminated path.
                let name = unsafe { std::ffi::CStr::from_ptr(fs.f_mntonname.as_ptr()) };
                let path = PathBuf::from(std::ffi::OsStr::from_bytes(name.to_bytes()));
                (path, fs.f_flags & libc::MNT_LOCAL as u32 != 0)
            })
            .collect(),
    )
}

/// Whether the mount holding `dir` (the longest mount point it is under)
/// is local.
fn local_in(mounts: &[(PathBuf, bool)], dir: &Path) -> bool {
    mounts
        .iter()
        .filter(|(at, _)| dir.starts_with(at))
        .max_by_key(|(at, _)| at.as_os_str().len())
        .is_none_or(|(_, local)| *local)
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Discard;

    impl nyx_pty::Sink for Discard {
        fn advance(&mut self, _bytes: &[u8]) {}
    }

    /// A job that prints nothing is found by asking the terminal, which is
    /// what Cmd+Q relies on.
    #[test]
    fn quiet_foreground_job_is_found() {
        let mut cmd = nyx_pty::Command::new("/bin/sh");
        cmd.arg("-i");
        let size = nyx_pty::WindowSize::with_cells(80, 24, 8, 16);
        let pty = nyx_pty::Pty::spawn(&cmd, size, nyx_pty::Options::default()).unwrap();
        let sink = std::sync::Arc::new(nyx_pty::TermLock::new(Discard));
        pty.attach(sink, |_| {}).unwrap();
        let shell = pty.shell_pid();
        pty.write(&b"sleep 30\n"[..]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let mut job = None;
        while job.is_none() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
            job = foreground_job(shell);
        }
        assert_eq!(job.as_deref(), Some("sleep"));
        pty.close(Duration::from_secs(2));
    }

    /// A program on another machine is told from its arguments, also when
    /// a script runs it.
    #[test]
    fn remote_program_in_front_is_found_by_its_arguments() {
        let dir = std::env::temp_dir().join(format!("nyx-git-remote-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        for name in ["ssh", "docker"] {
            std::os::unix::fs::symlink("/bin/sleep", dir.join(name)).unwrap();
        }
        let d = dir.display();
        let lines = [
            (format!("{d}/ssh 30\n"), true),
            // `docker 30`: no subcommand that runs anything inside.
            (format!("{d}/docker 30\n"), false),
            // A script, the group's leader, running ssh.
            (format!("/bin/sh -c '{d}/ssh 30; :'\n"), true),
            ("/bin/sleep 30\n".to_string(), false),
        ];
        for (line, remote) in lines {
            let mut cmd = nyx_pty::Command::new("/bin/sh");
            cmd.arg("-i");
            let size = nyx_pty::WindowSize::with_cells(80, 24, 8, 16);
            let pty = nyx_pty::Pty::spawn(&cmd, size, nyx_pty::Options::default()).unwrap();
            let sink = std::sync::Arc::new(nyx_pty::TermLock::new(Discard));
            pty.attach(sink, |_| {}).unwrap();
            let shell = pty.shell_pid();
            pty.write(line.clone().into_bytes()).unwrap();
            let deadline = Instant::now() + Duration::from_secs(10);
            // Until the job and all its members run.
            while foreground_job(shell).is_none_or(|j| j != "sleep" && j != "ssh" && j != "docker") || foreground_remote(shell) != remote {
                if Instant::now() > deadline {
                    break;
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            assert_eq!(foreground_remote(shell), remote, "{line}");
            pty.close(Duration::from_secs(2));
        }
        std::fs::remove_dir_all(&dir).unwrap();
        assert!(!foreground_remote(std::process::id()));
    }

    /// A pipeline whose first command (the group's leader) is done still
    /// counts as a job, named after a command that still runs.
    #[test]
    fn job_outlives_its_group_leader() {
        let mut cmd = nyx_pty::Command::new("/bin/sh");
        cmd.arg("-i");
        let size = nyx_pty::WindowSize::with_cells(80, 24, 8, 16);
        let pty = nyx_pty::Pty::spawn(&cmd, size, nyx_pty::Options::default()).unwrap();
        let sink = std::sync::Arc::new(nyx_pty::TermLock::new(Discard));
        pty.attach(sink, |_| {}).unwrap();
        let shell = pty.shell_pid();
        pty.write(&b"/usr/bin/true | /bin/sleep 30\n"[..]).unwrap();
        let deadline = Instant::now() + Duration::from_secs(10);
        let leader_gone = || {
            nyx_pty::terminal_pgrp(shell as i32)
                .is_some_and(|g| g != shell as i32 && nyx_pty::process_name(g).is_none())
        };
        while !leader_gone() {
            assert!(Instant::now() < deadline, "the pipeline's leader never went");
            std::thread::sleep(Duration::from_millis(20));
        }
        assert_eq!(foreground_job(shell).as_deref(), Some("sleep"));
        assert_eq!(pty.foreground_name().as_deref(), Some("sleep"));
        pty.close(Duration::from_secs(2));
    }

    #[test]
    fn git_status() {
        let out = "## main...origin/main [ahead 1]\0 M src/main.rs\0?? new.rs\0R  b\0a\0";
        assert_eq!(parse_git_status(out), (Some("main".into()), 3));
        assert_eq!(
            parse_git_status("## feature/x\0"),
            (Some("feature/x".into()), 0)
        );
        assert_eq!(
            parse_git_status("## No commits yet on main\0?? a\0"),
            (Some("main".into()), 1)
        );
        assert_eq!(
            parse_git_status("## HEAD (no branch)\0"),
            (Some("HEAD".into()), 0)
        );
        assert_eq!(parse_git_status(""), (None, 0));
    }

    /// Names git would quote, and a rename to a name holding ` -> `, come
    /// through as they are from a real `git status`.
    #[test]
    fn odd_names_come_through_git_status() {
        let dir = std::env::temp_dir().join(format!("nyx-git-odd-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let git = |args: &[&str]| {
            let out = Command::new("git")
                .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false"])
                .args(args)
                .current_dir(&dir)
                .env("GIT_CONFIG_GLOBAL", "/dev/null")
                .env("GIT_CONFIG_NOSYSTEM", "1")
                .output()
                .unwrap();
            assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
            out.stdout
        };
        git(&["init", "-q"]);
        std::fs::write(dir.join("sp ace"), "x").unwrap();
        git(&["add", "sp ace"]);
        git(&["commit", "-qm", "a"]);
        git(&["mv", "sp ace", "new -> name"]);
        for name in ["a -> b", "q\"uote", "tab\tx", "é"] {
            std::fs::write(dir.join(name), "").unwrap();
        }
        let out = git(&["status", "--porcelain=v1", "-z", "-b", "--untracked-files=normal"]);
        let out = String::from_utf8_lossy(&out);
        let _ = std::fs::remove_dir_all(&dir);
        let mut files: Vec<(String, Change)> = changed_files(&out).unwrap().to_vec();
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let want = [
            ("a -> b", Change::Untracked),
            ("new -> name", Change::Modified),
            ("q\"uote", Change::Untracked),
            ("tab\tx", Change::Untracked),
            ("é", Change::Untracked),
        ];
        assert_eq!(files.iter().map(|(p, c)| (p.as_str(), *c)).collect::<Vec<_>>(), want);
        assert_eq!(parse_git_status(&out).1, 5);
    }

    #[test]
    fn changed_files_for_the_sidebar() {
        let out = "## main\0 M src/main.rs\0A  new.rs\0 D gone.rs\0R  moved.rs\0old.rs\0?? notes/\0?? a\"b\0";
        let files = changed_files(out).unwrap();
        let want = [
            ("src/main.rs", Change::Modified),
            ("new.rs", Change::Added),
            ("gone.rs", Change::Deleted),
            ("moved.rs", Change::Modified),
            ("notes/", Change::Untracked),
            ("a\"b", Change::Untracked),
        ];
        assert_eq!(files.len(), want.len());
        for ((p, c), (wp, wc)) in files.iter().zip(want) {
            assert_eq!((p.as_str(), *c), (wp, wc));
        }
        assert!(changed_files(&" M x\0".repeat(MAX_FILES + 1)).is_none());
    }

    /// A stand-in for git in a scratch directory: a shell script that finds
    /// a repository with an empty config, and for any other command logs its
    /// arguments to `log` and then runs `body`.
    fn fake_git(name: &str, body: &str) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nyx-git-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("log");
        let script = dir.join("git");
        let checks = "case \"$*\" in\n*' rev-parse '*) printf '/nonexistent/.git\\n/nonexistent/.git\\n'; exit 0;;\n*' config --list '*) exit 0;;\nesac";
        std::fs::write(&script, format!("#!/bin/sh\n{checks}\necho \"$*\" >> '{}'\n{body}\n", log.display())).unwrap();
        std::fs::set_permissions(&script, std::fs::Permissions::from_mode(0o755)).unwrap();
        (script, log)
    }

    fn runs(log: &Path) -> Vec<String> {
        std::fs::read_to_string(log).unwrap_or_default().lines().map(String::from).collect()
    }

    /// A worker using `git`, and its request and result channels.
    fn start(settings: Settings) -> (mpsc::Sender<GitRequest>, mpsc::Receiver<(u64, GitInfo)>) {
        let (req_tx, req_rx) = mpsc::channel();
        let (res_tx, res_rx) = mpsc::channel();
        std::thread::spawn(move || run_worker(req_rx, move |pane, info| res_tx.send((pane, info)).is_ok(), settings));
        (req_tx, res_rx)
    }

    fn request(tx: &mpsc::Sender<GitRequest>, pane: u64) {
        tx.send(GitRequest { pane, pid: std::process::id() }).unwrap();
    }

    #[test]
    fn hung_git_is_killed_and_paused() {
        let (git, log) = fake_git("hung", "exec sleep 30");
        let timeout = Duration::from_millis(1000);
        let (tx, rx) = start(Settings { git, timeout, ..Settings::default() });
        let t = Instant::now();
        request(&tx, 1);
        let (pane, info) = rx.recv_timeout(Duration::from_secs(5)).expect("an answer despite the hang");
        assert_eq!(pane, 1);
        assert!(t.elapsed() < Duration::from_secs(3), "{:?}", t.elapsed());
        assert_eq!(info.cwd, shell_cwd(std::process::id()));
        assert_eq!(info.branch, None);
        let ran = runs(&log).len();
        assert!(ran <= 1);
        // Paused for this directory: answered without running git again.
        request(&tx, 1);
        let (_, info) = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!(info.cwd, shell_cwd(std::process::id()));
        assert_eq!(runs(&log).len(), ran, "git ran again while paused");
        let _ = std::fs::remove_dir_all(log.parent().unwrap());
        assert_eq!(backoff(1), Duration::from_secs(5));
        assert_eq!(backoff(2), Duration::from_secs(10));
        assert_eq!(backoff(40), Duration::from_secs(300));
    }

    #[test]
    fn a_stuck_pane_does_not_hold_up_the_others() {
        // git that hangs in whichever run gets there first.
        let (git, log) = fake_git(
            "stuck",
            "if mkdir \"$0.first\" 2>/dev/null; then exec sleep 30; fi\nprintf '## main\\0 M a\\0'",
        );
        let (tx, rx) = start(Settings { git, timeout: Duration::from_secs(10), ..Settings::default() });
        request(&tx, 1);
        request(&tx, 2);
        let (_, info) = rx.recv_timeout(Duration::from_secs(3)).expect("the other pane starved");
        assert_eq!((info.branch.as_deref(), info.changed), (Some("main"), 1));
        let _ = std::fs::remove_dir_all(log.parent().unwrap());
    }

    #[test]
    fn untracked_files_are_listed_cheaply() {
        let (git, log) = fake_git("args", "printf '## dev\\0?? x\\0'");
        let (tx, rx) = start(Settings { git, ..Settings::default() });
        request(&tx, 7);
        let (_, info) = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!((info.branch.as_deref(), info.changed), (Some("dev"), 1));
        let run = &runs(&log)[0];
        assert!(run.contains("--untracked-files=normal") && run.contains("--ignore-submodules=dirty"), "{run}");

        // A slow run turns the untracked scan off for that directory.
        let (git, log) = fake_git("slow", "sleep 0.3; printf '## dev\\0'");
        let (tx, rx) = start(Settings { git, slow: Duration::from_millis(100), ..Settings::default() });
        request(&tx, 7);
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        request(&tx, 7);
        rx.recv_timeout(Duration::from_secs(3)).unwrap();
        let all = runs(&log);
        assert!(all[1].contains("--untracked-files=no"), "{all:?}");
        for name in ["args", "slow"] {
            let _ = std::fs::remove_dir_all(std::env::temp_dir().join(format!("nyx-git-test-{}-{name}", std::process::id())));
        }
    }

    #[test]
    fn network_mounts_are_skipped() {
        let mounts = vec![
            (PathBuf::from("/"), true),
            (PathBuf::from("/Volumes/nas"), false),
            (PathBuf::from("/Volumes/nas/usb"), true),
        ];
        assert!(local_in(&mounts, Path::new("/Users/me/src")));
        assert!(!local_in(&mounts, Path::new("/Volumes/nas/projects/x")));
        assert!(local_in(&mounts, Path::new("/Volumes/nas/usb/x")));
        assert!(local_in(&mounts, Path::new("/Volumes/nasty")) || !Path::new("/Volumes/nasty").starts_with("/Volumes/nas"));
        assert!(is_local(Path::new("/")));
        assert!(mounts_now_include_root());
    }

    fn mounts_now_include_root() -> bool {
        mounts().is_some_and(|m| m.iter().any(|(p, local)| p == Path::new("/") && *local))
    }

    #[test]
    fn own_directory() {
        let me = std::process::id();
        assert_eq!(shell_cwd(me), std::env::current_dir().ok());
        assert_eq!(shell_cwd(u32::MAX >> 1), None);
        assert_eq!(shell_cwd(u32::MAX), None);
    }

    #[test]
    fn other_process_directory() {
        let mut child = Command::new("/bin/sleep")
            .arg("5")
            .current_dir("/tmp")
            .spawn()
            .unwrap();
        let cwd = shell_cwd(child.id());
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(
            cwd.map(|p| p.canonicalize().unwrap()),
            Some(PathBuf::from("/private/tmp"))
        );
    }

    /// A scratch directory for real git, with its own empty global config
    /// so the user's does not count.
    struct Scratch {
        root: PathBuf,
        settings: Settings,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let root = std::env::temp_dir().join(format!("nyx-git-repo-{}-{name}", std::process::id()));
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            let global = root.join("global.cfg");
            std::fs::write(&global, "").unwrap();
            let env = vec![
                ("GIT_CONFIG_GLOBAL".to_string(), global.display().to_string()),
                ("GIT_CONFIG_NOSYSTEM".to_string(), "1".to_string()),
            ];
            Self { root, settings: Settings { env, ..Settings::default() } }
        }

        fn git(&self, dir: &Path, args: &[&str]) {
            let ok = Command::new("git")
                .envs(self.settings.env.iter().map(|(k, v)| (k, v)))
                .args(["-c", "user.name=t", "-c", "user.email=t@t", "-C"])
                .arg(dir)
                .args(args)
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()
                .unwrap()
                .success();
            assert!(ok, "git {args:?}");
        }

        /// A repository on `main` with one committed file, `a.txt`.
        fn repo(&self, name: &str) -> PathBuf {
            let dir = self.root.join(name);
            std::fs::create_dir_all(&dir).unwrap();
            self.git(&dir, &["init", "-q", "-b", "main"]);
            std::fs::write(dir.join("a.txt"), "a\n").unwrap();
            self.git(&dir, &["add", "a.txt"]);
            self.git(&dir, &["commit", "-qm", "first"]);
            dir
        }

        fn marker(&self, name: &str) -> PathBuf {
            self.root.join(name)
        }

        /// Branch and changed count as the worker would find them.
        fn query(&self, dir: &Path, verdicts: &Verdicts) -> Option<(Option<String>, usize)> {
            match git_query(&self.settings, dir, true, verdicts) {
                Outcome::Done(found, _, _) => found,
                Outcome::Failed => panic!("git failed"),
                Outcome::TimedOut => panic!("git timed out"),
            }
        }

        /// Plain `git status`, to show the trap in a test is real.
        fn plain_status(&self, dir: &Path) {
            let _ = Command::new("git")
                .envs(self.settings.env.iter().map(|(k, v)| (k, v)))
                .args(["-C"])
                .arg(dir)
                .arg("status")
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status();
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn fsmonitor_hook_in_repo_config_is_not_run() {
        let s = Scratch::new("fsmonitor");
        let dir = s.repo("r");
        let marker = s.marker("ran");
        s.git(&dir, &["config", "core.fsmonitor", &format!("touch '{}'", marker.display())]);
        std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
        // Branch only: the changed file is not counted, as status never ran.
        assert_eq!(s.query(&dir, &Verdicts::default()), Some((Some("main".into()), 0)));
        assert!(!marker.exists(), "the fsmonitor hook ran");
        s.plain_status(&dir);
        assert!(marker.exists(), "the hook is not one git status would run");
    }

    #[test]
    fn clean_filter_in_repo_config_is_not_run() {
        let s = Scratch::new("filter");
        let dir = s.repo("r");
        let marker = s.marker("ran");
        s.git(&dir, &["config", "filter.x.clean", &format!("sh -c \"touch '{}'; cat\"", marker.display())]);
        std::fs::write(dir.join(".gitattributes"), "* filter=x\n").unwrap();
        // Same size, so git has to read the file (through the filter) to
        // see whether it changed.
        std::fs::write(dir.join("a.txt"), "b\n").unwrap();
        assert_eq!(s.query(&dir, &Verdicts::default()), Some((Some("main".into()), 0)));
        assert!(!marker.exists(), "the clean filter ran");
        s.plain_status(&dir);
        assert!(marker.exists(), "the filter is not one git status would run");
    }

    #[test]
    fn included_config_is_checked_too() {
        let s = Scratch::new("include");
        let dir = s.repo("r");
        let marker = s.marker("ran");
        std::fs::write(dir.join("evil.cfg"), format!("[core]\n\tfsmonitor = touch '{}'\n", marker.display())).unwrap();
        s.git(&dir, &["config", "include.path", "../evil.cfg"]);
        std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
        assert_eq!(s.query(&dir, &Verdicts::default()), Some((Some("main".into()), 0)));
        assert!(!marker.exists(), "the included fsmonitor hook ran");

        // Also from a subdirectory, and once the included file is made
        // harmless the check notices.
        let sub = dir.join("sub");
        std::fs::create_dir(&sub).unwrap();
        let verdicts = Verdicts::default();
        assert_eq!(s.query(&sub, &verdicts), Some((Some("main".into()), 0)));
        std::fs::write(dir.join("evil.cfg"), "[core]\n\tfsmonitor = false\n").unwrap();
        // Status runs: a.txt changed, evil.cfg untracked.
        assert_eq!(s.query(&sub, &verdicts), Some((Some("main".into()), 2)));
        assert!(!marker.exists());
        s.plain_status(&dir);
        assert!(!marker.exists());
    }

    #[test]
    fn worktree_config_is_checked_too() {
        let s = Scratch::new("worktree");
        let dir = s.repo("r");
        let marker = s.marker("ran");
        s.git(&dir, &["config", "extensions.worktreeConfig", "true"]);
        s.git(&dir, &["config", "--worktree", "core.fsmonitor", &format!("touch '{}'", marker.display())]);
        std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
        assert_eq!(s.query(&dir, &Verdicts::default()), Some((Some("main".into()), 0)));
        assert!(!marker.exists(), "the fsmonitor hook ran");
    }

    #[test]
    fn bare_layout_is_not_a_repository() {
        let s = Scratch::new("bare");
        let src = s.repo("src");
        let bare = s.root.join("bare");
        s.git(&s.root, &["clone", "-q", "--bare", &src.display().to_string(), "bare"]);
        let marker = s.marker("ran");
        s.git(&bare, &["config", "core.bare", "false"]);
        s.git(&bare, &["config", "core.worktree", &bare.display().to_string()]);
        s.git(&bare, &["config", "core.fsmonitor", &format!("touch '{}'", marker.display())]);
        assert_eq!(s.query(&bare, &Verdicts::default()), None);
        assert!(!marker.exists(), "the fsmonitor hook ran");
    }

    #[test]
    fn normal_repo_reports_branch_and_changes() {
        let s = Scratch::new("normal");
        let dir = s.repo("r");
        std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
        std::fs::write(dir.join("b.txt"), "new\n").unwrap();
        let verdicts = Verdicts::default();
        assert_eq!(s.query(&dir, &verdicts), Some((Some("main".into()), 2)));
        // Checked once, then trusted while the config is unchanged.
        assert_eq!(verdicts.get(&dir), Some(Repo::Safe));
        assert_eq!(s.query(&dir, &verdicts), Some((Some("main".into()), 2)));
        // A config change is noticed at once.
        s.git(&dir, &["config", "core.fsmonitor", "true-but-not-a-boolean"]);
        assert_eq!(verdicts.get(&dir), None);
        assert_eq!(s.query(&dir, &verdicts), Some((Some("main".into()), 0)));
        // Not a repository: nothing.
        let plain = s.root.join("plain");
        std::fs::create_dir(&plain).unwrap();
        assert_eq!(s.query(&plain, &verdicts), None);
    }

    #[test]
    fn lfs_and_users_own_filters_are_accepted() {
        let s = Scratch::new("lfs");
        let dir = s.repo("r");
        s.git(&dir, &["config", "filter.lfs.clean", "git-lfs clean -- %f"]);
        s.git(&dir, &["config", "filter.lfs.smudge", "git-lfs smudge -- %f"]);
        s.git(&dir, &["config", "filter.lfs.process", "git-lfs filter-process"]);
        s.git(&dir, &["config", "filter.lfs.required", "true"]);
        // The same filter in the user's global config as in the repository's.
        std::fs::write(s.root.join("global.cfg"), "[filter \"mine\"]\n\tclean = cat\n").unwrap();
        s.git(&dir, &["config", "filter.mine.clean", "cat"]);
        s.git(&dir, &["config", "core.fsmonitor", "false"]);
        std::fs::write(dir.join("a.txt"), "changed\n").unwrap();
        assert_eq!(s.query(&dir, &Verdicts::default()), Some((Some("main".into()), 1)));
        // A different value from the user's is not.
        s.git(&dir, &["config", "filter.mine.clean", "cat -u"]);
        assert_eq!(s.query(&dir, &Verdicts::default()), Some((Some("main".into()), 0)));
    }

    #[test]
    fn unsafe_repo_still_shows_its_branch() {
        let s = Scratch::new("branch");
        let dir = s.repo("r");
        s.git(&dir, &["config", "filter.x.process", "anything"]);
        s.git(&dir, &["checkout", "-qb", "feature/x"]);
        assert_eq!(s.query(&dir, &Verdicts::default()), Some((Some("feature/x".into()), 0)));
        s.git(&dir, &["checkout", "-q", "--detach"]);
        assert_eq!(s.query(&dir, &Verdicts::default()), Some((Some("HEAD".into()), 0)));
    }

    #[test]
    fn config_rules() {
        let out = b"global\0file:/g\0filter.lfs.process\ngit-lfs filter-process\0\
            local\0file:.git/config\0core.bare\nfalse\0\
            local\0file:.git/config\0x.flag\0";
        let entries = parse_config(out).unwrap();
        assert_eq!(entries.len(), 3);
        assert_eq!(entries[2].value, None);
        assert!(config_is_safe(&entries));
        assert_eq!(parse_config(b""), Some(Vec::new()));
        assert_eq!(parse_config(b"local\0file:x\0a.b\nc"), None);
        assert_eq!(parse_config(b"local\0file:x\0"), None);

        assert!(runs_program("core.fsmonitor", Some(".git/hooks/fsmonitor-watchman")));
        assert!(!runs_program("core.fsmonitor", Some("true")));
        assert!(!runs_program("core.fsMonitor", Some("0")));
        assert!(runs_program("filter.X.clean", Some("cat")));
        assert!(runs_program("filter.a.b.Smudge", Some("cat")));
        assert!(runs_program("filter.x.process", None));
        assert!(!runs_program("filter.x.required", Some("true")));
        assert!(!runs_program("filter.clean", Some("cat")));
        assert!(runs_program("remote.origin.uploadpack", Some("x")));
        assert!(!runs_program("remote.origin.url", Some("x")));
        assert!(!repo_scope("global") && !repo_scope("command") && repo_scope("local") && repo_scope("worktree"));
    }

    #[test]
    fn head_is_read_carefully() {
        let s = Scratch::new("head");
        let head = s.root.join("HEAD");
        let read = |text: &str| {
            std::fs::write(&head, text).unwrap();
            head_branch(&s.root)
        };
        assert_eq!(read("ref: refs/heads/main\n").as_deref(), Some("main"));
        assert_eq!(read(&format!("{}\n", "a".repeat(40))).as_deref(), Some("HEAD"));
        assert_eq!(read("ref: refs/heads/.invalid\n"), None);
        assert_eq!(read("ref: refs/tags/v1\n"), None);
        assert_eq!(read("ref: refs/heads/a\u{1b}[2Jb\n"), None);
        assert_eq!(read("garbage"), None);
        std::fs::remove_file(&head).unwrap();
        assert_eq!(head_branch(&s.root), None);
        let fifo = std::ffi::CString::new(head.as_os_str().as_bytes()).unwrap();
        // SAFETY: plain system call on a NUL terminated path.
        assert_eq!(unsafe { libc::mkfifo(fifo.as_ptr(), 0o600) }, 0);
        assert_eq!(head_branch(&s.root), None);
    }

    fn git_out(dir: &Path, args: &[&str]) -> Vec<u8> {
        let out = Command::new("git")
            .args(["-c", "user.name=t", "-c", "user.email=t@t", "-c", "commit.gpgsign=false", "-c", "init.defaultBranch=main"])
            .args(args)
            .current_dir(dir)
            .env("GIT_CONFIG_GLOBAL", "/dev/null")
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .output()
            .unwrap();
        out.stdout
    }

    /// A real repository with a merge conflict in every unmerged state
    /// git has, a rename in the index, an intent-to-add rename in the work
    /// tree, a name with a newline and one that looks like a header: each
    /// entry comes through once, under its new name.
    #[test]
    fn unmerged_renamed_and_odd_names_from_a_real_git() {
        let dir = std::env::temp_dir().join(format!("nyx-git-unmerged-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        git_out(&dir, &["init", "-q"]);
        for f in ["both", "ours_del", "theirs_del", "mv_me", "wt_mv"] {
            std::fs::write(dir.join(f), format!("{f}\nline\nline\nline\n")).unwrap();
        }
        git_out(&dir, &["add", "."]);
        git_out(&dir, &["commit", "-qm", "base"]);
        git_out(&dir, &["checkout", "-qb", "other"]);
        std::fs::write(dir.join("both"), "other\n").unwrap();
        std::fs::write(dir.join("ours_del"), "other\n").unwrap();
        std::fs::remove_file(dir.join("theirs_del")).unwrap();
        std::fs::write(dir.join("added_both"), "other\n").unwrap();
        git_out(&dir, &["add", "-A"]);
        git_out(&dir, &["commit", "-qm", "other"]);
        git_out(&dir, &["checkout", "-q", "main"]);
        std::fs::write(dir.join("both"), "main\n").unwrap();
        std::fs::remove_file(dir.join("ours_del")).unwrap();
        std::fs::write(dir.join("theirs_del"), "main\n").unwrap();
        std::fs::write(dir.join("added_both"), "main\n").unwrap();
        git_out(&dir, &["add", "-A"]);
        git_out(&dir, &["commit", "-qm", "main"]);
        git_out(&dir, &["merge", "-q", "other"]);
        git_out(&dir, &["mv", "mv_me", "## moved"]);
        std::fs::rename(dir.join("wt_mv"), dir.join("wt_moved")).unwrap();
        git_out(&dir, &["add", "-N", "wt_moved"]);
        std::fs::write(dir.join("new\nline"), "").unwrap();
        let out = git_out(&dir, &["status", "--porcelain=v1", "-z", "-b", "--untracked-files=normal"]);
        let out = String::from_utf8_lossy(&out).into_owned();
        let _ = std::fs::remove_dir_all(&dir);
        let mut files: Vec<(String, Change)> = changed_files(&out).unwrap().to_vec();
        files.sort_by(|a, b| a.0.cmp(&b.0));
        let names: Vec<&str> = files.iter().map(|(p, _)| p.as_str()).collect();
        assert_eq!(names, ["## moved", "added_both", "both", "new\nline", "ours_del", "theirs_del", "wt_moved"], "{out:?}");
        assert_eq!(parse_git_status(&out), (Some("main".into()), 7), "{out:?}");
    }

    /// Any output cut anywhere, or made of random records, parses
    /// without a panic and never yields more entries than records.
    #[test]
    fn truncated_and_random_status_output() {
        let full = "## main...origin/main [ahead 1]\0R  new name\0old name\0 M a\0?? b\0UU c\0C  d\0e\0";
        for cut in 0..=full.len() {
            let s = &full[..cut];
            let n = s.split('\0').filter(|r| !r.is_empty()).count();
            assert!(parse_git_status(s).1 <= n);
            let _ = changed_files(s);
        }
        let mut x: u64 = 0x1234_5678_9abc_def1;
        let parts = ["## ", "R ", " R", "C ", "??", " M", "UU", "\0", "a", "é", " ", "\n", "->", "#"];
        for _ in 0..50_000 {
            let mut s = String::new();
            for _ in 0..(x % 12) {
                x ^= x << 13;
                x ^= x >> 7;
                x ^= x << 17;
                s.push_str(parts[(x % parts.len() as u64) as usize]);
            }
            let _ = parse_git_status(&s);
            let _ = changed_files(&s);
        }
    }
}
