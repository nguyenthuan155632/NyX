//! Running `git`: never through a shell, with an environment that makes its
//! output stable and machine-readable, and with a time limit that kills the
//! whole process group for commands that talk to a remote.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::{Error, Result, classify};

/// The program to run. `git` from `PATH`.
const GIT: &str = "git";

/// Variables that would point git at another repository or index than the
/// one we ask about. A shell that NyX was started from may have them set.
pub(crate) const REPO_ENV: &[&str] = &[
    "GIT_DIR",
    "GIT_WORK_TREE",
    "GIT_INDEX_FILE",
    "GIT_OBJECT_DIRECTORY",
    "GIT_ALTERNATE_OBJECT_DIRECTORIES",
    "GIT_COMMON_DIR",
    "GIT_NAMESPACE",
    "GIT_PREFIX",
    "GIT_EXTERNAL_DIFF",
    "GIT_DIFF_OPTS",
];

/// One git invocation being put together.
pub(crate) struct Git {
    cmd: Command,
    stdin: Option<Vec<u8>>,
    timeout: Option<Duration>,
    max_stdout: Option<usize>,
}

/// What a finished git printed.
pub(crate) struct Output {
    pub status: ExitStatus,
    pub stdout: Vec<u8>,
    pub stderr: Vec<u8>,
    /// Stdout was longer than the cap and was cut there; git was stopped.
    pub truncated: bool,
}

impl Git {
    /// `git` run in `dir`. `read_only` commands also skip the optional index
    /// refresh, so a status in the panel never fights the user's own git for
    /// `index.lock`.
    pub fn new(dir: &Path, read_only: bool) -> Self {
        let mut cmd = Command::new(GIT);
        cmd.current_dir(dir)
            .stdin(Stdio::null())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .env("LC_ALL", "C")
            .env("LANGUAGE", "C")
            .env("GIT_TERMINAL_PROMPT", "0")
            .env("GIT_PAGER", "cat")
            .env("PAGER", "cat")
            .env("GIT_EDITOR", "true")
            // Paths we pass are file names, never globs or `:(magic)`.
            .env("GIT_LITERAL_PATHSPECS", "1")
            // Its own group, so a time-out can kill ssh or a remote helper too.
            .process_group(0);
        for name in REPO_ENV {
            cmd.env_remove(name);
        }
        if read_only {
            cmd.env("GIT_OPTIONAL_LOCKS", "0").arg("--no-optional-locks");
        }
        cmd.args(["-c", "core.quotepath=off", "-c", "color.ui=false", "-c", "core.pager=cat"]);
        Git { cmd, stdin: None, timeout: None, max_stdout: None }
    }

    /// Adds one argument.
    pub fn arg(mut self, arg: impl AsRef<OsStr>) -> Self {
        self.cmd.arg(arg);
        self
    }

    /// Adds arguments.
    pub fn args<I, S>(mut self, args: I) -> Self
    where
        I: IntoIterator<Item = S>,
        S: AsRef<OsStr>,
    {
        self.cmd.args(args);
        self
    }

    /// Feeds `data` on stdin.
    pub fn stdin(mut self, data: Vec<u8>) -> Self {
        self.stdin = Some(data);
        self
    }

    /// Kills git and everything it started after `timeout`.
    pub fn timeout(mut self, timeout: Duration) -> Self {
        self.timeout = Some(timeout);
        self
    }

    /// Keeps at most `max` bytes of stdout; git is stopped past that.
    pub fn max_stdout(mut self, max: usize) -> Self {
        self.max_stdout = Some(max);
        self
    }

    /// Runs to the end and returns what it printed, whatever the exit status.
    pub fn output(mut self) -> Result<Output> {
        run_process(&mut self.cmd, self.stdin.take(), self.timeout, self.max_stdout, Program::Git)
    }

    /// Runs and returns stdout when git succeeded, else the classified error.
    pub fn run(self) -> Result<Vec<u8>> {
        let out = self.output()?;
        out.ok()?;
        Ok(out.stdout)
    }

    /// Starts git and hands over its stdout to read as it comes; for output
    /// that is consumed until enough has been seen.
    pub fn stream(mut self) -> Result<Stream> {
        let mut child = spawn(&mut self.cmd, Program::Git)?;
        let stdout = child.stdout.take().expect("stdout is piped");
        let mut stderr = child.stderr.take().expect("stderr is piped");
        let stderr_thread = thread::spawn(move || {
            let mut buf = Vec::new();
            let _ = stderr.read_to_end(&mut buf);
            buf
        });
        Ok(Stream { child, stdout: Some(stdout), stderr_thread: Some(stderr_thread) })
    }
}

impl Output {
    /// The classified error when git failed.
    pub fn ok(&self) -> Result<()> {
        if self.status.success() || (self.truncated && self.status.signal() == Some(libc::SIGPIPE)) {
            Ok(())
        } else if self.stderr.iter().all(u8::is_ascii_whitespace) {
            // Some refusals go to stdout, such as commit's "nothing to commit".
            Err(classify(&self.stdout))
        } else {
            Err(classify(&self.stderr))
        }
    }
}

/// A running git whose stdout is read incrementally.
pub(crate) struct Stream {
    child: Child,
    stdout: Option<ChildStdout>,
    stderr_thread: Option<thread::JoinHandle<Vec<u8>>>,
}

impl Stream {
    /// The output to read.
    pub fn stdout(&mut self) -> &mut ChildStdout {
        self.stdout.as_mut().expect("stdout is still open")
    }

    /// Stops reading early: git gets a broken pipe and exits.
    pub fn stop(mut self) {
        self.stdout = None;
        kill_group(&mut self.child);
        if let Some(t) = self.stderr_thread.take() {
            let _ = t.join();
        }
    }

    /// Waits for git after its output was read to the end.
    pub fn finish(mut self) -> Result<()> {
        self.stdout = None;
        let status = self.child.wait().map_err(|e| io_error(e, Program::Git))?;
        let stderr = self.stderr_thread.take().and_then(|t| t.join().ok()).unwrap_or_default();
        if status.success() { Ok(()) } else { Err(classify(&stderr)) }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        if self.stderr_thread.is_some() {
            self.stdout = None;
            kill_group(&mut self.child);
            if let Some(t) = self.stderr_thread.take() {
                let _ = t.join();
            }
        }
    }
}

/// The programs this crate runs, for spawn errors.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Program {
    /// `git`.
    Git,
    /// The GitHub CLI, `gh`.
    Gh,
    /// `ssh -G`, to resolve a host alias.
    Ssh,
}

impl Program {
    fn name(self) -> &'static str {
        match self {
            Program::Git => "git",
            Program::Gh => "gh",
            Program::Ssh => "ssh",
        }
    }

    fn missing(self) -> Error {
        match self {
            Program::Git => Error::GitMissing,
            Program::Gh => Error::GhMissing,
            Program::Ssh => Error::Other("ssh is not installed".into()),
        }
    }
}

/// The most stderr kept; git's messages are a few lines, and a background
/// process a hook left behind could keep writing.
const MAX_STDERR: usize = 1 << 20;

/// Runs a prepared command to the end: feeds `stdin`, reads stdout (capped
/// at `max_stdout`) and stderr, and after `timeout` kills the command's
/// whole process group. The command must have been put in its own process
/// group (`process_group(0)`) with piped stdout and stderr.
///
/// The call ends when the program exits, not when its pipes close: a hook
/// may start a background process (a watcher, `nohup … &`) that inherits
/// them and keeps them open for as long as it runs. Once the program has
/// exited, everything it wrote is already in the pipes, so what is there is
/// read and the rest is left to that process. The time limit runs from the
/// start to the end of the call.
pub(crate) fn run_process(cmd: &mut Command, stdin: Option<Vec<u8>>, timeout: Option<Duration>, max_stdout: Option<usize>, program: Program) -> Result<Output> {
    if stdin.is_some() {
        cmd.stdin(Stdio::piped());
    }
    let deadline = timeout.map(|t| Instant::now() + t);
    let mut child = spawn(cmd, program)?;
    if let (Some(mut pipe), Some(data)) = (child.stdin.take(), stdin) {
        // The program may exit without reading it all (a hook failed); the
        // broken pipe is then expected and the exit status tells. Not joined:
        // a background process holding the pipe must not hold up the call.
        thread::spawn(move || {
            let _ = pipe.write_all(&data);
        });
    }
    let mut out = Pipe::new(child.stdout.take().map(OwnedFd::from), max_stdout);
    let mut err = Pipe::new(child.stderr.take().map(OwnedFd::from), Some(MAX_STDERR));
    let mut status = None;
    loop {
        out.read();
        err.read();
        if status.is_none() {
            status = child.try_wait().map_err(|e| io_error(e, program))?;
        }
        if status.is_some() {
            // Exited: everything it wrote is in the pipes now. Read that, and
            // leave whatever a process it left behind writes later.
            out.read();
            err.read();
            break;
        }
        let now = Instant::now();
        if deadline.is_some_and(|d| now >= d) {
            kill_group(&mut child);
            return Err(Error::TimedOut);
        }
        if out.fd.is_none() && err.fd.is_none() {
            // Both pipes closed (or stdout cut at the cap): only the exit is
            // left to wait for.
            match deadline {
                None => status = Some(child.wait().map_err(|e| io_error(e, program))?),
                Some(d) => match wait_until(&mut child, d, program)? {
                    Some(s) => status = Some(s),
                    None => {
                        kill_group(&mut child);
                        return Err(Error::TimedOut);
                    }
                },
            }
            break;
        }
        let wait = deadline.map_or(POLL_STEP, |d| (d - now).min(POLL_STEP));
        poll(&[&out, &err], wait);
    }
    let status = status.expect("the loop ends with an exit status");
    Ok(Output { status, stdout: out.buf, stderr: err.buf, truncated: out.truncated })
}

/// How long one wait for output lasts before the exit status is checked
/// again.
const POLL_STEP: Duration = Duration::from_millis(20);

/// One output pipe, read without blocking.
struct Pipe {
    /// Closed (`None`) at end of file or at the cap.
    fd: Option<std::fs::File>,
    buf: Vec<u8>,
    max: Option<usize>,
    truncated: bool,
}

impl Pipe {
    fn new(fd: Option<OwnedFd>, max: Option<usize>) -> Pipe {
        let fd = fd.map(|fd| {
            // SAFETY: fcntl on a descriptor this function owns.
            unsafe {
                let flags = libc::fcntl(fd.as_raw_fd(), libc::F_GETFL);
                libc::fcntl(fd.as_raw_fd(), libc::F_SETFL, flags | libc::O_NONBLOCK);
            }
            std::fs::File::from(fd)
        });
        Pipe { fd, buf: Vec::new(), max, truncated: false }
    }

    /// Reads everything available now. Past the cap the pipe is closed,
    /// which stops git with SIGPIPE instead of reading a huge diff only to
    /// throw it away.
    fn read(&mut self) {
        let Some(fd) = self.fd.as_mut() else { return };
        let mut chunk = [0u8; 64 * 1024];
        loop {
            match fd.read(&mut chunk) {
                Ok(0) => break,
                Ok(n) => {
                    self.buf.extend_from_slice(&chunk[..n]);
                    if let Some(max) = self.max
                        && self.buf.len() > max
                    {
                        self.buf.truncate(max);
                        self.truncated = true;
                        break;
                    }
                }
                Err(e) if e.kind() == io::ErrorKind::Interrupted => {}
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => return,
                Err(_) => break,
            }
        }
        self.fd = None;
    }
}

/// Waits until one of the open pipes has something to read (or is closed),
/// at most `wait`.
fn poll(pipes: &[&Pipe], wait: Duration) {
    let mut fds: Vec<libc::pollfd> = pipes.iter().filter_map(|p| p.fd.as_ref()).map(|f| libc::pollfd { fd: f.as_raw_fd(), events: libc::POLLIN, revents: 0 }).collect();
    let ms = wait.as_millis().clamp(1, 1000) as libc::c_int;
    // SAFETY: `fds` is a valid array of `fds.len()` pollfd structs.
    unsafe {
        libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, ms);
    }
}

fn spawn(cmd: &mut Command, program: Program) -> Result<Child> {
    let dir = cmd.get_current_dir().map(Path::to_path_buf);
    cmd.spawn().map_err(|e| {
        // A missing working directory fails the spawn with the same NotFound
        // as a missing program; only the second means it is not installed.
        if let Some(dir) = dir.filter(|d| !d.is_dir()) {
            return Error::Other(format!("No such folder: {}", dir.display()));
        }
        if e.kind() == io::ErrorKind::NotFound { program.missing() } else { io_error(e, program) }
    })
}

fn io_error(e: io::Error, program: Program) -> Error {
    Error::Other(format!("Could not run {}: {e}", program.name()))
}

/// Waits for the child until `deadline`; `None` when it is still running.
fn wait_until(child: &mut Child, deadline: Instant, program: Program) -> Result<Option<ExitStatus>> {
    loop {
        if let Some(status) = child.try_wait().map_err(|e| io_error(e, program))? {
            return Ok(Some(status));
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(None);
        }
        thread::sleep((deadline - now).min(Duration::from_millis(20)));
    }
}

/// Kills git and the helpers it started (ssh, remote helpers, hooks), which
/// would otherwise keep the output pipes open, then reaps git.
fn kill_group(child: &mut Child) {
    if let Ok(None) = child.try_wait() {
        // The child leads its own group (process_group(0)), so its pid is the
        // group id.
        let pgid = child.id() as libc::pid_t;
        // SAFETY: plain syscall on a group this process created.
        unsafe {
            libc::kill(-pgid, libc::SIGKILL);
        }
        let _ = child.kill();
    }
    let _ = child.wait();
}

/// Checks a revision or ref argument before it reaches git's command line,
/// where a leading `-` would be read as an option.
pub(crate) fn check_rev(rev: &str) -> Result<()> {
    if rev.is_empty() || rev.starts_with('-') || rev.contains('\0') || rev.chars().any(char::is_control) {
        return Err(Error::InvalidName(format!("Not a valid revision: {:?}", rev)));
    }
    Ok(())
}

/// Bytes git printed for a path, as a path. Unix paths are bytes, so this is
/// exact even for names that are not UTF-8.
pub(crate) fn bytes_to_path(bytes: &[u8]) -> std::path::PathBuf {
    use std::os::unix::ffi::OsStringExt;
    OsString::from_vec(bytes.to_vec()).into()
}

/// One trimmed line of output as text: the last newline removed, nothing else.
pub(crate) fn line(bytes: &[u8]) -> &[u8] {
    bytes.strip_suffix(b"\n").unwrap_or(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn revisions_that_look_like_options_are_refused() {
        assert!(check_rev("main").is_ok());
        assert!(check_rev("origin/feat/x").is_ok());
        assert!(check_rev("HEAD~2").is_ok());
        for bad in ["", "-x", "--force", "a\0b", "a\nb"] {
            assert!(matches!(check_rev(bad), Err(Error::InvalidName(_))), "{bad:?}");
        }
    }

    #[test]
    fn missing_folder_is_not_missing_git() {
        let err = Git::new(Path::new("/nonexistent/nyx-git-test"), true).arg("--version").run().unwrap_err();
        assert!(matches!(err, Error::Other(m) if m.contains("No such folder")));
    }
}
