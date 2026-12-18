//! Status line facts about a shell (its directory, git branch and changed
//! file count), gathered on a worker thread so the UI never waits for git.

use std::collections::HashMap;
use std::ffi::{CStr, c_int, c_void};
use std::os::unix::ffi::OsStrExt;
use std::path::PathBuf;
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
}

pub struct GitRequest {
    pub pane: u64,
    pub pid: u32,
}

// libproc, part of libSystem.
unsafe extern "C" {
    fn proc_pidinfo(pid: c_int, flavor: c_int, arg: u64, buffer: *mut c_void, size: c_int)
    -> c_int;
    fn proc_name(pid: c_int, buffer: *mut c_void, size: u32) -> c_int;
    fn proc_listchildpids(pid: c_int, buffer: *mut c_void, size: c_int) -> c_int;
}

const PROC_PIDVNODEPATHINFO: c_int = 9;
/// `struct proc_vnodepathinfo`: two `vnode_info_path` (current and root
/// directory), each a 152-byte `vnode_info` followed by a MAXPATHLEN path.
const VNODEPATHINFO_SIZE: usize = 2352;
const CDIR_PATH_OFFSET: usize = 152;
const MAXPATHLEN: usize = 1024;

fn process_name(pid: u32) -> Option<String> {
    let mut buf = [0u8; 64];
    // SAFETY: the buffer is valid for `buf.len()` bytes.
    let n = unsafe { proc_name(pid as c_int, buf.as_mut_ptr().cast(), buf.len() as u32) };
    (n > 0).then(|| String::from_utf8_lossy(&buf[..n as usize]).into_owned())
}

fn first_child(pid: u32) -> Option<u32> {
    let mut pids = [0 as c_int; 16];
    let size = std::mem::size_of_val(&pids) as c_int;
    // SAFETY: the buffer is valid for `size` bytes; the call returns a count.
    let n = unsafe { proc_listchildpids(pid as c_int, pids.as_mut_ptr().cast(), size) };
    (n > 0).then(|| pids[0] as u32).filter(|&p| p > 0)
}

fn process_cwd(pid: u32) -> Option<PathBuf> {
    let mut buf = [0u8; VNODEPATHINFO_SIZE];
    // SAFETY: the buffer has the size of `struct proc_vnodepathinfo`, which
    // is what this flavor fills in.
    let n = unsafe {
        proc_pidinfo(
            pid as c_int,
            PROC_PIDVNODEPATHINFO,
            0,
            buf.as_mut_ptr().cast(),
            buf.len() as c_int,
        )
    };
    if n as usize != VNODEPATHINFO_SIZE {
        return None;
    }
    let path = &buf[CDIR_PATH_OFFSET..CDIR_PATH_OFFSET + MAXPATHLEN];
    let path = CStr::from_bytes_until_nul(path).ok()?;
    let path = std::ffi::OsStr::from_bytes(path.to_bytes());
    let path = PathBuf::from(path);
    path.is_absolute().then_some(path)
}

/// Working directory of the shell started as process `pid`. The default shell
/// runs under `login`, whose own directory never changes, so for `login` this
/// looks at its child, the shell. A few system calls; cheap enough to call on
/// the UI thread.
pub fn shell_cwd(pid: u32) -> Option<PathBuf> {
    // `login` runs as root, so its name may not be readable: treat that the
    // same as seeing "login".
    let shell = match process_name(pid) {
        Some(name) if name != "login" => pid,
        _ => first_child(pid).unwrap_or(pid),
    };
    process_cwd(shell)
}

/// The directory of shell `pid`, and the git branch and changed-file count
/// there. Spawns `git`; worker thread only.
fn git_info(pid: u32) -> GitInfo {
    let Some(cwd) = shell_cwd(pid) else {
        return GitInfo::default();
    };
    let status = Command::new("git")
        .arg("--no-optional-locks")
        .arg("-C")
        .arg(&cwd)
        .args(["status", "--porcelain=v1", "-b"])
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).into_owned());
    let (branch, changed) = status.map_or((None, 0), |s| parse_git_status(&s));
    GitInfo {
        cwd: Some(cwd),
        branch,
        changed,
    }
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

/// Runs git queries off the UI thread, at most once per `GIT_INTERVAL` per
/// pane: a request arriving sooner waits here, never on the UI thread.
/// `send` delivers a result and returns false once nobody listens anymore.
pub fn worker(requests: mpsc::Receiver<GitRequest>, send: impl Fn(u64, GitInfo) -> bool) {
    let mut last_run: HashMap<u64, Instant> = HashMap::new();
    let mut queue: Vec<(Instant, GitRequest)> = Vec::new();
    loop {
        let received = match queue.iter().map(|(due, _)| *due).min() {
            None => match requests.recv() {
                Ok(req) => Some(req),
                Err(_) => return,
            },
            Some(due) => match requests.recv_timeout(due.saturating_duration_since(Instant::now()))
            {
                Ok(req) => Some(req),
                Err(RecvTimeoutError::Timeout) => None,
                Err(RecvTimeoutError::Disconnected) => return,
            },
        };
        let now = Instant::now();
        last_run.retain(|_, at| now.duration_since(*at) < GIT_INTERVAL);
        if let Some(req) = received
            && !queue.iter().any(|(_, q)| q.pane == req.pane)
        {
            let due = last_run.get(&req.pane).map_or(now, |at| *at + GIT_INTERVAL);
            queue.push((due, req));
        }
        let (ready, waiting): (Vec<_>, Vec<_>) = queue.drain(..).partition(|(due, _)| *due <= now);
        queue = waiting;
        for (_, req) in ready {
            let info = git_info(req.pid);
            last_run.insert(req.pane, Instant::now());
            if !send(req.pane, info) {
                return;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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

    #[test]
    fn own_directory() {
        let me = std::process::id();
        assert_eq!(shell_cwd(me), std::env::current_dir().ok());
        assert!(process_name(me).is_some());
        assert_eq!(shell_cwd(u32::MAX >> 1), None);
    }

    #[test]
    fn other_process_directory() {
        let mut child = Command::new("/bin/sleep")
            .arg("5")
            .current_dir("/tmp")
            .spawn()
            .unwrap();
        let cwd = process_cwd(child.id());
        let _ = child.kill();
        let _ = child.wait();
        assert_eq!(
            cwd.map(|p| p.canonicalize().unwrap()),
            Some(PathBuf::from("/private/tmp"))
        );
    }
}
