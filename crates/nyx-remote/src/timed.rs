//! Reading and writing that ends at a set time, however little comes at once.

use std::io::{self, ErrorKind, Read, Write};
use std::net::{Shutdown, TcpStream};
use std::time::{Duration, Instant};

/// `stream` until a moment. A peer that sends a byte now and then does not get
/// more time by it.
pub(crate) struct Timed<'a> {
    stream: &'a TcpStream,
    until: Instant,
}

impl<'a> Timed<'a> {
    pub(crate) fn new(stream: &'a TcpStream, until: Instant) -> Self {
        Self { stream, until }
    }

    pub(crate) fn within(stream: &'a TcpStream, time: Duration) -> Self {
        Self::new(stream, Instant::now() + time)
    }

    fn left(&self) -> io::Result<Option<Duration>> {
        let left = self.until.saturating_duration_since(Instant::now());
        // No time at all would mean to wait forever.
        if left.is_zero() { Err(ErrorKind::TimedOut.into()) } else { Ok(Some(left)) }
    }
}

/// A socket out of time says `WouldBlock` on unix.
fn timed_out(error: io::Error) -> io::Error {
    if error.kind() == ErrorKind::WouldBlock { ErrorKind::TimedOut.into() } else { error }
}

impl Read for Timed<'_> {
    fn read(&mut self, into: &mut [u8]) -> io::Result<usize> {
        self.stream.set_read_timeout(self.left()?)?;
        self.stream.read(into).map_err(timed_out)
    }
}

impl Write for Timed<'_> {
    fn write(&mut self, from: &[u8]) -> io::Result<usize> {
        self.stream.set_write_timeout(self.left()?)?;
        self.stream.write(from).map_err(timed_out)
    }

    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// End `stream` so that the last thing sent on it arrives: a socket closed
/// with something unread in it takes back what is still on its way. So what
/// comes is read and dropped, for `time` at most, until the other side closes.
pub(crate) fn part(stream: &TcpStream, time: Duration) {
    let _ = stream.shutdown(Shutdown::Write);
    let mut rest = Timed::within(stream, time);
    let mut dropped = [0; 4096];
    while matches!(rest.read(&mut dropped), Ok(1..)) {}
    let _ = stream.shutdown(Shutdown::Both);
}
