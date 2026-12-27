//! One connection, from its first byte to its end.

use std::io::{self, Write};
use std::net::TcpStream;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use super::peers::PeerId;
use super::shared::Shared;
use super::{pairing, session};
use crate::look_hand::Pace;
use crate::noise;
use crate::preamble::{self, Purpose, Status, Unread};
use crate::timed::{self, Timed};

/// A connection that was let in. It is closed and forgotten when this is
/// dropped, however its thread ends.
pub(crate) struct Visit {
    pub shared: Arc<Shared>,
    pub id: PeerId,
    pub stream: Arc<TcpStream>,
    pub pace: Mutex<Pace>,
}

impl Visit {
    pub(crate) fn new(shared: Arc<Shared>, id: PeerId, stream: Arc<TcpStream>) -> Self {
        Self { shared, id, stream, pace: Mutex::default() }
    }

    /// Answer the preamble with no, and why.
    pub(crate) fn refuse(&self, io: &mut Timed, status: Status) -> io::Result<()> {
        io.write_all(&[status as u8])?;
        timed::part(&self.stream, self.shared.timing.refusal);
        Ok(())
    }

    /// Say that the client has the wrong key.
    pub(crate) fn wrong_key(&self, io: &mut Timed) -> io::Result<()> {
        noise::refuse(io)?;
        timed::part(&self.stream, self.shared.timing.refusal);
        Ok(())
    }
}

impl Drop for Visit {
    fn drop(&mut self) {
        self.shared.leave(self.id);
    }
}

/// Everything that a peer says until it is known has to be here before
/// `handshake` is up, so one that says nothing, or little by little, is gone
/// by then.
pub(crate) fn serve(visit: &Visit) {
    // Without it a short message waits for the one before to be confirmed.
    let _ = visit.stream.set_nodelay(true);
    let mut io = Timed::within(&visit.stream, visit.shared.timing.handshake);
    // An error here is a peer that went, or did not keep to the protocol.
    // There is nobody to tell.
    let _ = match preamble::read(&mut io) {
        Ok(Purpose::Pair) => pairing::serve(visit, io),
        Ok(Purpose::Session(device)) => session::serve(visit, io, device),
        Err(Unread::Version) => visit.refuse(&mut io, Status::Version),
        Err(Unread::Stranger) => Ok(()),
    };
}

/// Turn a client away for which there is no room. This is on the thread of the
/// listener, so it takes `time` at most.
pub(crate) fn busy(stream: &TcpStream, time: Duration) {
    if Timed::within(stream, time).write_all(&[Status::Busy as u8]).is_ok() {
        timed::part(stream, time);
    }
}
