//! A running git whose output is read as it comes.

use std::io::{self, Read};
use std::process::Child;
use std::time::{Duration, Instant};

use super::{MAX_STDERR, POLL_STEP, Pipe, Program, TOOK_TOO_LONG, io_error, kill_group, poll};
use crate::error::{Error, Result, classify};

/// A running git whose stdout is read through [`Read`]. A read waits for
/// output only until the time limit. Once git has ended, what is in the pipe
/// is all there is, even when a process it left behind holds the pipe open.
/// Dropping a stream kills git.
pub(crate) struct Stream {
    child: Child,
    out: Pipe,
    /// Read along, so that git never waits with its warnings. Past the cap
    /// they are dropped: a log with many of them is still a log.
    err: Pipe,
    deadline: Instant,
    ended: bool,
}

impl Stream {
    /// Reads from `child`, which has until `deadline`.
    pub fn new(mut child: Child, deadline: Instant) -> Stream {
        let out = Pipe::new(child.stdout.take().map(Into::into), None);
        let mut err = Pipe::new(child.stderr.take().map(Into::into), Some(MAX_STDERR));
        err.drain = true;
        Stream { child, out, err, deadline, ended: false }
    }

    /// Waits for git after its output was read to the end, and says whether
    /// it succeeded.
    pub fn finish(mut self) -> Result<()> {
        self.out.fd = None;
        loop {
            // Asked before reading: what an ended git wrote is in the pipe.
            let status = self.child.try_wait().map_err(|e| io_error(e, Program::Git))?;
            let more = self.err.read_some();
            if let Some(status) = status
                && (!more || self.err.truncated)
            {
                return if status.success() { Ok(()) } else { Err(classify(&self.err.buf)) };
            }
            let left = self.left();
            if left.is_zero() {
                return Err(Error::Other(TOOK_TOO_LONG.into()));
            }
            if !more {
                // With both pipes closed it ends about now.
                let step = if self.err.fd.is_some() { POLL_STEP } else { Duration::from_millis(1) };
                poll([&self.err], left.min(step));
            }
        }
    }

    fn left(&self) -> Duration {
        self.deadline.saturating_duration_since(Instant::now())
    }
}

impl Read for Stream {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        loop {
            let left = self.left();
            if left.is_zero() {
                return Err(io::Error::new(io::ErrorKind::TimedOut, TOOK_TOO_LONG));
            }
            let Some(out) = self.out.fd.as_mut() else { return Ok(0) };
            match out.read(buf) {
                Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                read => return read,
            }
            if self.ended {
                return Ok(0);
            }
            let [out, err] = poll([&self.out, &self.err], left.min(POLL_STEP));
            if err {
                self.err.read_some();
            }
            if !out {
                self.ended = self.child.try_wait()?.is_some();
            }
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        kill_group(&mut self.child);
    }
}

#[cfg(test)]
mod tests {
    use std::os::unix::process::CommandExt;
    use std::process::{Command, Stdio};

    use super::*;

    /// A stream of what a shell prints, which takes the place of git.
    fn shell(script: &str) -> Stream {
        let child = Command::new("/bin/sh").args(["-c", script]).stdout(Stdio::piped()).stderr(Stdio::piped()).process_group(0).spawn().unwrap();
        Stream::new(child, Instant::now() + Duration::from_secs(20))
    }

    #[test]
    fn warnings_past_the_cap_are_read_and_dropped() {
        let mut stream = shell("printf first >&2; head -c 3000000 /dev/zero >&2; echo out");
        let mut out = Vec::new();
        stream.read_to_end(&mut out).unwrap();
        assert_eq!(out, b"out\n");
        assert_eq!((stream.err.buf.len(), stream.err.truncated), (MAX_STDERR, true));
        assert!(stream.err.buf.starts_with(b"first"));
        assert_eq!(stream.finish(), Ok(()));
    }

    #[test]
    fn dropping_a_stream_kills_and_reaps() {
        let mut stream = shell("echo out; exec yes");
        let pid = stream.child.id() as libc::pid_t;
        stream.read_exact(&mut [0; 100]).unwrap();
        // SAFETY: signal 0 only asks whether the process is there.
        let there = || unsafe { libc::kill(pid, 0) == 0 };
        assert!(there());
        drop(stream);
        // Not even as a zombie.
        assert!(!there());
    }
}
