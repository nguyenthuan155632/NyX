//! Running `git`: never through a shell, with an environment that makes its
//! output stable and machine-readable, and with a time limit that kills the
//! whole process group for commands that talk to a remote.

use std::ffi::{OsStr, OsString};
use std::io::{self, Read, Write};
use std::os::fd::{AsRawFd, OwnedFd};
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::path::Path;
use std::process::{Child, Command, ExitStatus, Stdio};
use std::thread;
use std::time::{Duration, Instant};

use crate::error::{Error, Result, classify};

mod stream;

use stream::Stream;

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

/// Why a read failed that ran into its time limit. `Error::TimedOut` is for
/// what talks to a remote.
const TOOK_TOO_LONG: &str = "Git took too long and was stopped";

/// One git invocation being put together.
pub(crate) struct Git {
    cmd: Command,
    read_only: bool,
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
    /// Why stdout could not be read to its end.
    broken: Option<io::Error>,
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
        Git { cmd, read_only, stdin: None, timeout: None, max_stdout: None }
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

    /// Sets a variable of git's environment, and of what git starts.
    pub fn env(mut self, name: &str, value: impl AsRef<OsStr>) -> Self {
        self.cmd.env(name, value);
        self
    }

    /// Takes a variable out of git's environment.
    pub fn env_remove(mut self, name: &str) -> Self {
        self.cmd.env_remove(name);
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
        let out = run_process(&mut self.cmd, self.stdin.take(), self.timeout, self.max_stdout, Program::Git).map_err(|e| match e {
            Error::TimedOut if self.read_only => Error::Other(TOOK_TOO_LONG.into()),
            e => e,
        })?;
        // What changes the repository has done so, whatever became of its
        // output: there the exit status tells.
        if self.read_only { out.unbroken() } else { Ok(out) }
    }

    /// Runs and returns stdout when git succeeded, else the classified error.
    pub fn run(self) -> Result<Vec<u8>> {
        let out = self.output()?;
        out.whole()?;
        Ok(out.stdout)
    }

    /// Starts git and hands over its stdout to read as it comes; for output
    /// that is consumed until enough has been seen. Kills git after
    /// `timeout`.
    pub fn stream(mut self, timeout: Duration) -> Result<Stream> {
        Ok(Stream::new(spawn(&mut self.cmd, Program::Git)?, Instant::now() + timeout))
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

    /// An error when stdout could not be read to its end, which looks like
    /// the end otherwise.
    pub fn unbroken(self) -> Result<Output> {
        match &self.broken {
            Some(e) => Err(Error::Other(format!("The output could not be read: {e}"))),
            None => Ok(self),
        }
    }

    /// As [`ok`](Output::ok), and an error too when stdout was cut: for
    /// output that means something else when its end is missing.
    pub fn whole(&self) -> Result<()> {
        if self.truncated {
            return Err(Error::Other(format!("Git printed more than {} MB", self.stdout.len() >> 20)));
        }
        self.ok()
    }

    /// What git printed; `None` when it says with exit status 1 that there is
    /// nothing. With any other it failed, and cannot tell.
    pub fn if_any(&self) -> Result<Option<&[u8]>> {
        if !self.truncated && self.status.code() == Some(1) {
            return Ok(None);
        }
        self.whole()?;
        Ok(Some(&self.stdout))
    }

    /// As [`if_any`](Output::if_any), for one line.
    pub fn line_if_any(&self) -> Result<Option<String>> {
        let Some(out) = self.if_any()? else { return Ok(None) };
        let line = out.strip_suffix(b"\n").ok_or_else(broke_off)?;
        Ok(Some(String::from_utf8_lossy(line).into_owned()))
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
        poll([&out, &err], wait);
    }
    let status = status.expect("the loop ends with an exit status");
    Ok(Output { status, stdout: out.buf, stderr: err.buf, truncated: out.truncated, broken: out.error })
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
    /// Past the cap, read on and drop what comes instead of closing.
    drain: bool,
    /// Why it was closed, when that was not its end nor the cap.
    error: Option<io::Error>,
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
        Pipe { fd, buf: Vec::new(), max, truncated: false, drain: false, error: None }
    }

    /// Reads everything available now. Past the cap the pipe is closed,
    /// which stops git with SIGPIPE instead of reading a huge diff only to
    /// throw it away.
    fn read(&mut self) {
        while self.read_some() {}
    }

    /// Reads once; false when there is nothing more for now.
    fn read_some(&mut self) -> bool {
        let Some(fd) = self.fd.as_mut() else { return false };
        let mut chunk = [0u8; 64 * 1024];
        match fd.read(&mut chunk) {
            Ok(0) => {}
            Ok(n) => {
                self.buf.extend_from_slice(&chunk[..n]);
                let Some(max) = self.max.filter(|&max| self.buf.len() > max) else {
                    return true;
                };
                self.buf.truncate(max);
                self.truncated = true;
                if self.drain {
                    return true;
                }
            }
            Err(e) if e.kind() == io::ErrorKind::Interrupted => return true,
            Err(e) if e.kind() == io::ErrorKind::WouldBlock => return false,
            Err(e) => self.error = Some(e),
        }
        self.fd = None;
        false
    }
}

/// Waits until one of the open pipes has something to read (or is closed),
/// at most `wait`; which of them do.
fn poll<const N: usize>(pipes: [&Pipe; N], wait: Duration) -> [bool; N] {
    // A closed one is -1, which poll skips.
    let mut fds = pipes.map(|p| libc::pollfd { fd: p.fd.as_ref().map_or(-1, |f| f.as_raw_fd()), events: libc::POLLIN, revents: 0 });
    let ms = wait.as_millis().clamp(1, 1000) as libc::c_int;
    // SAFETY: `fds` is a valid array of `fds.len()` pollfd structs.
    let ready = unsafe { libc::poll(fds.as_mut_ptr(), fds.len() as libc::nfds_t, ms) };
    // After an error (a signal) nothing is said of them.
    fds.map(|f| ready > 0 && f.revents != 0)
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
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait().map_err(|e| io_error(e, program))? {
            return Ok(Some(status));
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(None);
        }
        // Short at first: a program that was killed, or closed its pipes,
        // ends about now.
        let step = ((now - start) / 8).clamp(Duration::from_micros(200), Duration::from_millis(20));
        thread::sleep((deadline - now).min(step));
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
        reap(child, KILL_WAIT);
    }
}

/// How long to wait for a program that was killed.
const KILL_WAIT: Duration = Duration::from_secs(1);

/// Reaps a program that was killed. One that waits for a disk that does not
/// answer goes only when the disk does, and nobody is to wait for that: after
/// `wait` a thread takes over.
fn reap(child: &mut Child, wait: Duration) {
    if let Ok(None) = wait_until(child, Instant::now() + wait, Program::Git) {
        let pid = child.id() as libc::pid_t;
        thread::spawn(move || {
            // SAFETY: plain syscall. Nobody else waits for this child from
            // here on, so its id is not another process's yet.
            while unsafe { libc::waitpid(pid, std::ptr::null_mut(), 0) } == -1 && io::Error::last_os_error().kind() == io::ErrorKind::Interrupted {}
        });
    }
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

/// The records in `bytes`, each of which git ends with a NUL. An error when
/// the last one has none: the output was cut off there, whatever git's exit
/// status says. (Between two records nothing tells.)
pub(crate) fn records(bytes: &[u8]) -> Result<impl Iterator<Item = &[u8]>> {
    if bytes.last().is_some_and(|&b| b != 0) {
        return Err(broke_off());
    }
    Ok(bytes.split_inclusive(|&b| b == 0).map(|r| &r[..r.len() - 1]))
}

/// The records of a `--format` of `n` fields that each end with a NUL; git
/// adds a newline to each record.
pub(crate) fn rows(bytes: &[u8], n: usize) -> Result<Vec<Vec<&[u8]>>> {
    let mut fields = records(bytes.strip_suffix(b"\n").unwrap_or(bytes))?;
    let mut rows = Vec::new();
    while let Some(first) = fields.next() {
        let mut row = vec![first.strip_prefix(b"\n").unwrap_or(first)];
        row.extend(fields.by_ref().take(n - 1));
        if row.len() < n {
            return Err(broke_off());
        }
        rows.push(row);
    }
    Ok(rows)
}

/// Why a list is not used that lacks its end, or a part of a record.
pub(crate) fn broke_off() -> Error {
    Error::Other("Git's output broke off".into())
}

/// The one line that git printed, as text: an id or the name of a ref.
pub(crate) fn text(bytes: &[u8]) -> String {
    String::from_utf8_lossy(line(bytes)).into_owned()
}

/// One trimmed line of output as text: the last newline removed, nothing else.
pub(crate) fn line(bytes: &[u8]) -> &[u8] {
    bytes.strip_suffix(b"\n").unwrap_or(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn output_that_cannot_be_read_is_not_output_that_ends() {
        let (reader, mut writer) = io::pipe().unwrap();
        writer.write_all(b"some").unwrap();
        let mut good = Pipe::new(Some(reader.into()), Some(10));
        good.read();
        assert!(good.fd.is_some() && good.error.is_none(), "nothing more for now");
        drop(writer);
        good.read();
        assert!(good.fd.is_none() && good.error.is_none(), "the end");
        assert_eq!(good.buf, b"some");
        // The writing end cannot be read.
        let (_reader, writer) = io::pipe().unwrap();
        let mut bad = Pipe::new(Some(writer.into()), Some(10));
        bad.read();
        assert!(bad.fd.is_none() && bad.error.is_some());
        let output = |pipe: Pipe| Output { status: ExitStatus::default(), stdout: pipe.buf, stderr: Vec::new(), truncated: pipe.truncated, broken: pipe.error };
        assert!(output(good).unbroken().is_ok());
        assert!(output(bad).unbroken().is_err_and(|e| e.to_string().starts_with("The output could not be read")));
    }

    #[test]
    fn a_program_that_does_not_go_is_reaped_later() {
        let mut child = Command::new("/bin/cat").stdin(Stdio::piped()).stdout(Stdio::null()).spawn().unwrap();
        let (stdin, pid) = (child.stdin.take(), child.id() as libc::pid_t);
        reap(&mut child, Duration::ZERO);
        drop(child);
        // SAFETY: signal 0 only asks whether the process is there; a zombie
        // is.
        let there = || unsafe { libc::kill(pid, 0) == 0 };
        assert!(there());
        drop(stdin);
        let end = Instant::now() + Duration::from_secs(20);
        while there() && Instant::now() < end {
            thread::sleep(Duration::from_millis(1));
        }
        assert!(!there());
    }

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
