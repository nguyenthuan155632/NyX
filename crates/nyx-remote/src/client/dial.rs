//! Finding the Mac: the first address where something answers the preamble.

use std::io::{ErrorKind, Read, Write};
use std::net::{SocketAddr, TcpStream, ToSocketAddrs};
use std::sync::mpsc;
use std::thread;
use std::time::{Duration, Instant};

use crate::preamble::{Purpose, Status};
use crate::timed::Timed;

/// A Mac that answered.
pub(crate) struct Answer {
    pub stream: TcpStream,
    pub status: Status,
    /// Which of the addresses it was at.
    pub addr: String,
}

/// Try `addrs` in their order until `until`, each for its share of the time
/// that is left. `None` when nothing answered at any of them.
pub(crate) fn dial(addrs: &[String], purpose: &Purpose, until: Instant) -> Option<Answer> {
    addrs.iter().enumerate().find_map(|(i, addr)| {
        let until = share(until, addrs.len() - i);
        let found = resolve(addr, until);
        let (stream, status) = found.iter().enumerate().find_map(|(i, at)| knock(*at, purpose, share(until, found.len() - i)))?;
        Some(Answer { stream, status, addr: addr.clone() })
    })
}

/// When the first of `among` has to be done, for the others to get as long.
fn share(until: Instant, among: usize) -> Instant {
    let now = Instant::now();
    now + until.saturating_duration_since(now) / among.max(1) as u32
}

fn left(until: Instant) -> Option<Duration> {
    Some(until.saturating_duration_since(Instant::now())).filter(|left| !left.is_zero())
}

/// Say what this is for, and hear what the Mac says to it.
fn knock(at: SocketAddr, purpose: &Purpose, until: Instant) -> Option<(TcpStream, Status)> {
    let stream = TcpStream::connect_timeout(&at, left(until)?).ok()?;
    // Without it a short message waits for the one before to be confirmed.
    let _ = stream.set_nodelay(true);
    let mut io = Timed::new(&stream, until);
    // One that has no room says so without waiting for the preamble, and may
    // be gone before all of it is sent.
    match io.write_all(&purpose.preamble()) {
        Err(error) if error.kind() == ErrorKind::TimedOut => return None,
        _ => {}
    }
    let mut status = [0];
    io.read_exact(&mut status).ok()?;
    let status = Status::from_byte(status[0])?;
    Some((stream, status))
}

/// The addresses that `addr`, a `host:port`, stands for. The system looks up a
/// name for as long as it likes, so that is on a thread of its own, and nobody
/// waits for it past `until`.
fn resolve(addr: &str, until: Instant) -> Vec<SocketAddr> {
    if let Ok(addr) = addr.parse() {
        return vec![addr];
    }
    let (found, wait) = mpsc::channel();
    let addr = addr.to_owned();
    let started = thread::Builder::new().name("remote lookup".into()).spawn(move || {
        let _ = found.send(addr.to_socket_addrs().map(Vec::from_iter).unwrap_or_default());
    });
    match (started, left(until)) {
        (Ok(_), Some(left)) => wait.recv_timeout(left).unwrap_or_default(),
        _ => Vec::new(),
    }
}
