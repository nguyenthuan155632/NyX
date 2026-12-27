//! One git run of the worker: its whole output, or none of it.

use std::io::{self, ErrorKind, Read};
use std::os::fd::AsRawFd;
use std::os::unix::process::{CommandExt, ExitStatusExt};
use std::process::{Child, ChildStdout, Command, ExitStatus, Stdio};
use std::time::{Duration, Instant};

use super::Outcome;

/// What a git that ended well printed, and the time it had of all processors
/// together, which can be many times what the clock says.
pub(super) struct Said {
    pub out: Vec<u8>,
    pub cpu: Duration,
}

/// Runs `cmd` and returns what it printed; `None` when git itself says that
/// it failed. An answer that is not complete is an error and its beginning
/// is dropped, however good it looks: when git prints more than `max` bytes,
/// is not done by `deadline` (both kill it), dies of a signal, or cannot be
/// read.
pub(super) fn run(mut cmd: Command, max: usize, deadline: Instant) -> Result<Option<Said>, Outcome> {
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
    let mut child = child.map_err(|_| Outcome::Failed)?;
    let mut ended = None;
    let out = whole_output(&mut child, &mut ended, max, deadline);
    if out.is_err() && ended.is_none() {
        kill(child);
    }
    out
}

/// Reads until git has ended. Its output may stay open after that, held by a
/// process it left behind, so neither the end of a run nor that of a killed
/// one waits for the pipe to close. `ended` is how git ended, once it has.
fn whole_output(child: &mut Child, ended: &mut Option<(ExitStatus, Duration)>, max: usize, deadline: Instant) -> Result<Option<Said>, Outcome> {
    let mut pipe = child.stdout.take().filter(do_not_block).ok_or(Outcome::Failed)?;
    let mut out = Vec::new();
    let mut got = Got::Some;
    loop {
        // Asked before reading: all that an ended git wrote is in the pipe.
        if ended.is_none() {
            *ended = reap(child).map_err(|_| Outcome::Failed)?;
        }
        if got != Got::End {
            got = read(&mut pipe, &mut out, max)?;
            if got == Got::End {
                // It ends about now: ask again before the first wait.
                continue;
            }
        }
        if let Some((status, cpu)) = ended.filter(|_| got != Got::Some) {
            return match status.code() {
                Some(0) => Ok(Some(Said { out, cpu })),
                Some(_) => Ok(None),
                None => Err(Outcome::Failed),
            };
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Err(Outcome::GaveUp);
        }
        match got {
            Got::Some => {}
            Got::Nothing => wait(&pipe, left.min(Duration::from_millis(20))),
            // Closed as it ends, so this is over in no time.
            Got::End => std::thread::sleep(left.min(Duration::from_millis(1))),
        }
    }
}

/// `Child::try_wait`, which also tells the processor time of the child and
/// of what it waited for itself. Only once: `child` does not know that it is
/// gone, and asks the system in vain.
fn reap(child: &Child) -> io::Result<Option<(ExitStatus, Duration)>> {
    let pid = child.id() as libc::pid_t;
    let mut status = 0;
    // SAFETY: wait4 fills in the status and the zeroed struct it is given.
    let (got, usage) = unsafe {
        let mut usage: libc::rusage = std::mem::zeroed();
        (libc::wait4(pid, &mut status, libc::WNOHANG, &mut usage), usage)
    };
    let time = |t: libc::timeval| Duration::new(t.tv_sec as u64, t.tv_usec as u32 * 1000);
    match got {
        0 => Ok(None),
        -1 => Err(io::Error::last_os_error()),
        _ => Ok(Some((ExitStatus::from_raw(status), time(usage.ru_utime) + time(usage.ru_stime)))),
    }
}

/// What one read brought.
#[derive(Clone, Copy, Debug, PartialEq)]
enum Got {
    /// Bytes; there may be more.
    Some,
    /// Nothing for now.
    Nothing,
    /// The end of the output.
    End,
}

/// Reads what is there onto the end of `out`, which gets `max` bytes at most.
fn read(from: &mut impl Read, out: &mut Vec<u8>, max: usize) -> Result<Got, Outcome> {
    let mut chunk = [0; 64 << 10];
    match from.read(&mut chunk) {
        Ok(0) => Ok(Got::End),
        Ok(n) if n > max - out.len() => Err(Outcome::GaveUp),
        Ok(n) => {
            out.extend_from_slice(&chunk[..n]);
            Ok(Got::Some)
        }
        Err(e) if e.kind() == ErrorKind::Interrupted => Ok(Got::Some),
        Err(e) if e.kind() == ErrorKind::WouldBlock => Ok(Got::Nothing),
        Err(_) => Err(Outcome::Failed),
    }
}

/// Has reads of `pipe` return at once when there is nothing; false when that
/// cannot be set.
fn do_not_block(pipe: &ChildStdout) -> bool {
    let fd = pipe.as_raw_fd();
    // SAFETY: plain system calls on a descriptor that `pipe` keeps open.
    unsafe {
        let flags = libc::fcntl(fd, libc::F_GETFL);
        flags != -1 && libc::fcntl(fd, libc::F_SETFL, flags | libc::O_NONBLOCK) != -1
    }
}

/// Waits until `pipe` has something to read or is closed, at most `time`.
fn wait(pipe: &ChildStdout, time: Duration) {
    let mut fd = libc::pollfd { fd: pipe.as_raw_fd(), events: libc::POLLIN, revents: 0 };
    // Rounded up, or the last wait before the deadline would not wait.
    let ms = time.as_millis() as libc::c_int + 1;
    // SAFETY: `fd` is one valid pollfd.
    unsafe { libc::poll(&mut fd, 1, ms) };
}

/// Kills git and its process group, unless it has ended; reaps it on a thread
/// of its own, since a process stuck on a dead mount may take long to go.
fn kill(mut child: Child) {
    if !matches!(child.try_wait(), Ok(None)) {
        return;
    }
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

#[cfg(test)]
mod tests;
