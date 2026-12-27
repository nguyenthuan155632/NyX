//! Messages through the encrypted channel, once the handshake is done.
//!
//! A message is its length as a big-endian `u32` and its bytes, cut into as
//! many Noise messages as it needs, each in a frame. A message begins with a
//! frame of its own, and no frame is without a part of one. Each direction
//! counts its Noise messages from 0, so one that is missing, sent twice or
//! changed on the way does not open, and the connection ends.

use std::io::{self, ErrorKind, Write};
use std::sync::Arc;

use snow::StatelessTransportState;

use crate::frame::{self, MAX_FRAME};
use crate::limits::{MAX_FIRST, MAX_MESSAGE};

/// How much longer a Noise message is than what is in it.
const TAG: usize = 16;
const LENGTH: usize = 4;

/// The end that sends.
pub(crate) struct Sealer {
    noise: Arc<StatelessTransportState>,
    sent: u64,
}

/// The end that receives. Until [`Opener::trust`] it takes only short
/// messages.
pub(crate) struct Opener {
    noise: Arc<StatelessTransportState>,
    opened: u64,
    most: usize,
}

/// The two ends of a channel, for one side of it.
pub(crate) fn channel(noise: StatelessTransportState) -> (Sealer, Opener) {
    let noise = Arc::new(noise);
    (Sealer { noise: noise.clone(), sent: 0 }, Opener { noise, opened: 0, most: MAX_FIRST })
}

impl Sealer {
    pub(crate) fn send(&mut self, to: &mut impl Write, message: &[u8]) -> io::Result<()> {
        if message.len() > MAX_MESSAGE {
            return Err(io::Error::new(ErrorKind::InvalidInput, "the message is too long"));
        }
        let mut whole = Vec::with_capacity(LENGTH + message.len());
        whole.extend((message.len() as u32).to_be_bytes());
        whole.extend(message);
        whole.chunks(MAX_FRAME - TAG).try_for_each(|part| self.part(to, part))
    }

    /// Send one part of a message, whatever is in it.
    pub(crate) fn part(&mut self, to: &mut impl Write, part: &[u8]) -> io::Result<()> {
        let mut sealed = vec![0; part.len() + TAG];
        let length = self.noise.write_message(self.sent, part, &mut sealed).map_err(io::Error::other)?;
        self.sent += 1;
        frame::write(to, &sealed[..length])
    }
}

impl Opener {
    /// Take messages of any length up to [`MAX_MESSAGE`], now that the other
    /// side is known.
    pub(crate) fn trust(&mut self) {
        self.most = MAX_MESSAGE;
    }

    /// The next message, out of as many frames as it takes. `frame` reads one.
    pub(crate) fn message(&mut self, mut frame: impl FnMut(&mut Vec<u8>) -> io::Result<()>) -> io::Result<Vec<u8>> {
        let (mut sealed, mut part) = (Vec::new(), Vec::new());
        self.open(&mut frame, &mut sealed, &mut part)?;
        let Some((length, start)) = part.split_first_chunk::<LENGTH>() else {
            return Err(bad("a message without a length"));
        };
        let length = u32::from_be_bytes(*length) as usize;
        if length > self.most {
            return Err(bad("the message is too long"));
        }
        let mut message = Vec::with_capacity(length);
        message.extend(start);
        while message.len() < length {
            self.open(&mut frame, &mut sealed, &mut part)?;
            message.extend(&part);
        }
        if message.len() > length { Err(bad("more than the message in its last part")) } else { Ok(message) }
    }

    /// Open one frame into `part`.
    fn open(&mut self, frame: &mut impl FnMut(&mut Vec<u8>) -> io::Result<()>, sealed: &mut Vec<u8>, part: &mut Vec<u8>) -> io::Result<()> {
        frame(sealed)?;
        part.resize(sealed.len(), 0);
        let length = self.noise.read_message(self.opened, sealed, part).map_err(|_| bad("what came does not open"))?;
        if length == 0 {
            return Err(bad("a part with nothing in it"));
        }
        self.opened += 1;
        part.truncate(length);
        Ok(())
    }
}

fn bad(why: &str) -> io::Error {
    io::Error::new(ErrorKind::InvalidData, why)
}
