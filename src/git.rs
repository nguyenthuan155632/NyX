//! Status line facts about a shell (its directory, git branch and changed
//! file count, and the job in its foreground), gathered on a worker thread
//! so the UI never waits for git.

use std::collections::HashMap;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::os::unix::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::time::{Duration, Instant};

/// Minimum time between two git status queries for one pane.
const GIT_INTERVAL: Duration = Duration::from_secs(1);

/// What the background worker found out about a shell.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct GitInfo {
    pub cwd: Option<PathBuf>,
    pub branch: Option<String>,
    pub changed: usize,
    /// Name of the foreground job, when it is not the shell itself.
    pub process: Option<String>,
}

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

/// Branch name and number of changed files from `git status --porcelain=v1 -b`.
fn parse_git_status(out: &str) -> (Option<String>, usize) {
    let mut lines = out.lines();
    let branch = lines
        .next()
        .and_then(|l| l.strip_prefix("## "))
        .map(|head| {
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
    (branch, lines.filter(|l| !l.is_empty()).count())
}

/// How the worker runs git. `Settings::default()` is what Nyx uses; tests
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
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            git: PathBuf::from("git"),
            timeout: Duration::from_secs(2),
            max_running: 4,
            slow: Duration::from_millis(500),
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

/// How a git run ended.
enum Outcome {
    Done(Option<String>, Duration),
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
                if !send(pane, GitInfo { cwd, branch, changed, process }) {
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
            let (git, timeout, dir) = (settings.git.clone(), settings.timeout, cwd.clone());
            let started = std::thread::Builder::new().name("nyx-git-run".into()).spawn(move || {
                let outcome = git_status(&git, &dir, untracked, timeout);
                let _ = tx.send(Msg::Finished { run, outcome });
            });
            let r = Running {
                run,
                pane,
                cwd,
                process,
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
    };
    match outcome {
        Outcome::Done(out, took) => {
            state.paused = None;
            if r.untracked && took > settings.slow {
                state.slow = Some(r.cwd.clone());
            } else if state.slow.as_ref() != Some(&r.cwd) {
                state.slow = None;
            }
            if let Some(out) = out {
                (info.branch, info.changed) = parse_git_status(&out);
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

/// `git status` in `dir`, killed after `timeout`. `Done(None)` when git ran
/// but failed (not a repository).
fn git_status(git: &Path, dir: &Path, untracked: bool, timeout: Duration) -> Outcome {
    let start = Instant::now();
    let mut cmd = Command::new(git);
    cmd
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(dir)
        .args([
            "status",
            "--porcelain=v1",
            "-b",
            "--ignore-submodules=dirty",
            if untracked { "--untracked-files=normal" } else { "--untracked-files=no" },
        ])
        .stdin(Stdio::null())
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
        return Outcome::Failed;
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
            return Outcome::Failed;
        }
    }
    let deadline = start + timeout;
    let Ok(out) = rx.recv_timeout(deadline.saturating_duration_since(Instant::now())) else {
        kill(child);
        return Outcome::TimedOut;
    };
    loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                let out = status.success().then(|| String::from_utf8_lossy(&out).into_owned());
                return Outcome::Done(out, start.elapsed());
            }
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            Ok(None) => {
                kill(child);
                return Outcome::TimedOut;
            }
            Err(_) => return Outcome::Failed,
        }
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
        let out = "## main...origin/main [ahead 1]\n M src/main.rs\n?? new.rs\n";
        assert_eq!(parse_git_status(out), (Some("main".into()), 2));
        assert_eq!(
            parse_git_status("## feature/x\n"),
            (Some("feature/x".into()), 0)
        );
        assert_eq!(
            parse_git_status("## No commits yet on main\n?? a\n"),
            (Some("main".into()), 1)
        );
        assert_eq!(
            parse_git_status("## HEAD (no branch)\n"),
            (Some("HEAD".into()), 0)
        );
        assert_eq!(parse_git_status(""), (None, 0));
    }

    /// A stand-in for git in a scratch directory: a shell script that logs
    /// its arguments to `log` and then runs `body`.
    fn fake_git(name: &str, body: &str) -> (PathBuf, PathBuf) {
        use std::os::unix::fs::PermissionsExt;
        let dir = std::env::temp_dir().join(format!("nyx-git-test-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let log = dir.join("log");
        let script = dir.join("git");
        std::fs::write(&script, format!("#!/bin/sh\necho \"$*\" >> '{}'\n{body}\n", log.display())).unwrap();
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
            "if mkdir \"$0.first\" 2>/dev/null; then exec sleep 30; fi\nprintf '## main\\n M a\\n'",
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
        let (git, log) = fake_git("args", "printf '## dev\\n?? x\\n'");
        let (tx, rx) = start(Settings { git, ..Settings::default() });
        request(&tx, 7);
        let (_, info) = rx.recv_timeout(Duration::from_secs(3)).unwrap();
        assert_eq!((info.branch.as_deref(), info.changed), (Some("dev"), 1));
        let run = &runs(&log)[0];
        assert!(run.contains("--untracked-files=normal") && run.contains("--ignore-submodules=dirty"), "{run}");

        // A slow run turns the untracked scan off for that directory.
        let (git, log) = fake_git("slow", "sleep 0.3; printf '## dev\\n'");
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
}
