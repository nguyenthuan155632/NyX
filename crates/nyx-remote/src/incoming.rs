//! What comes in on a connection that is up.

use std::io;
use std::net::TcpStream;
use std::sync::Arc;
use std::time::Duration;

use crate::frame;
use crate::seal::Opener;
use crate::timed::Timed;

/// The messages of the other side, in order. It may be silent for `silence`
/// and no longer: a frame has to be here, all of it, that long after the last.
pub(crate) struct Incoming {
    stream: Arc<TcpStream>,
    opener: Opener,
    silence: Duration,
}

impl Incoming {
    pub(crate) fn new(stream: Arc<TcpStream>, mut opener: Opener, silence: Duration) -> Self {
        opener.trust();
        Self { stream, opener, silence }
    }

    pub(crate) fn next(&mut self) -> io::Result<Vec<u8>> {
        let Self { stream, opener, silence } = self;
        opener.message(|body| frame::read(&mut Timed::within(stream, *silence), body))
    }
}
