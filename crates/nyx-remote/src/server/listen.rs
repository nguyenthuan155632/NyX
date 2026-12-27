//! The door: who is let in, and who is turned away before anything is read.

use std::io::{self, ErrorKind};
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr, TcpListener, TcpStream};
use std::sync::Arc;
use std::thread;
use std::time::Duration;

use super::connection;
use super::shared::Shared;
use crate::address;

/// How long to wait after the system could not give a connection, as when
/// too many files are open.
const PAUSE: Duration = Duration::from_millis(50);

/// Listen at `port` on every address of this machine, or on 127.0.0.1 alone.
pub(crate) fn bind(port: u16, loopback: bool) -> io::Result<TcpListener> {
    if loopback {
        return TcpListener::bind((Ipv4Addr::LOCALHOST, port));
    }
    // This takes IPv4 too. Without IPv6 on the machine, that is all there is.
    TcpListener::bind((Ipv6Addr::UNSPECIFIED, port)).or_else(|error| match error.kind() {
        ErrorKind::AddrInUse | ErrorKind::PermissionDenied => Err(error),
        _ => TcpListener::bind((Ipv4Addr::UNSPECIFIED, port)),
    })
}

/// Let phones in until the server stops.
pub(crate) fn run(shared: &Arc<Shared>, listener: &TcpListener) {
    loop {
        let came = listener.accept();
        if shared.peers.stopped() {
            return;
        }
        match came {
            Ok((stream, from)) => welcome(shared, stream, from),
            Err(_) => thread::sleep(PAUSE),
        }
    }
}

/// Let `from` in, or not. One that is not from around here gets no answer, and
/// nothing of what it says is read.
pub(crate) fn welcome(shared: &Arc<Shared>, stream: TcpStream, from: SocketAddr) {
    if !address::private(from.ip()) {
        return;
    }
    let stream = Arc::new(stream);
    match shared.peers.enter(&stream) {
        // When there is no thread to be had, dropping the visit closes it.
        Some(id) => {
            let visit = connection::Visit::new(shared.clone(), id, stream);
            let _ = shared.spawn("remote phone", move |_| connection::serve(&visit));
        }
        None => connection::busy(&stream, shared.timing.refusal),
    }
}

/// Have `run` notice that the server stopped: it waits for somebody to come.
pub(crate) fn wake(port: u16) {
    for ip in [IpAddr::from(Ipv4Addr::LOCALHOST), IpAddr::from(Ipv6Addr::LOCALHOST)] {
        if TcpStream::connect_timeout(&(ip, port).into(), Duration::from_millis(250)).is_ok() {
            return;
        }
    }
}
