//! The handshake, `Noise_NNpsk0_25519_ChaChaPoly_SHA256`: both sides show that
//! they have the same key without sending it, and make new keys for this one
//! connection. Who learns the key later cannot read what was said before.
//!
//! The client speaks first. The server hears whether it has the key before it
//! answers anything, and one that has not gets a frame with nothing in it.

use std::io::{self, Read, Write};

use snow::{Builder, HandshakeState};

use crate::frame;
use crate::seal::{self, Opener, Sealer};

const PATTERN: &str = "Noise_NNpsk0_25519_ChaChaPoly_SHA256";
/// How long both handshake messages are: a public key and the tag of nothing.
const MESSAGE: usize = 48;

/// Why there is no channel.
#[derive(Debug)]
pub(crate) enum Failure {
    /// The other side has another key.
    Key,
    /// The connection ended or took too long.
    Io(io::Error),
}

impl From<io::Error> for Failure {
    fn from(error: io::Error) -> Self {
        Failure::Io(error)
    }
}

fn builder<'a>(key: &'a [u8; 32], preamble: &'a [u8]) -> Result<Builder<'a>, snow::Error> {
    Builder::new(PATTERN.parse()?).psk(0, key)?.prologue(preamble)
}

/// Nothing that comes over the network makes one of these.
fn broken(error: snow::Error) -> Failure {
    Failure::Io(io::Error::other(error))
}

fn say(noise: &mut HandshakeState, io: &mut impl Write) -> Result<(), Failure> {
    let mut message = [0; MESSAGE];
    let length = noise.write_message(&[], &mut message).map_err(broken)?;
    Ok(frame::write(io, &message[..length])?)
}

fn hear_one(noise: &mut HandshakeState, io: &mut impl Read) -> Result<(), Failure> {
    let mut message = Vec::new();
    frame::read(io, &mut message)?;
    if message.len() != MESSAGE {
        return Err(Failure::Key);
    }
    noise.read_message(&message, &mut [0; MESSAGE]).map(|_| ()).map_err(|_| Failure::Key)
}

fn done(noise: HandshakeState) -> Result<(Sealer, Opener), Failure> {
    noise.into_stateless_transport_mode().map(seal::channel).map_err(broken)
}

/// The side of the phone.
pub(crate) fn call(io: &mut (impl Read + Write), key: &[u8; 32], preamble: &[u8]) -> Result<(Sealer, Opener), Failure> {
    let mut noise = builder(key, preamble).and_then(Builder::build_initiator).map_err(broken)?;
    say(&mut noise, io)?;
    hear_one(&mut noise, io)?;
    done(noise)
}

/// A client that has the key and waits for the answer.
pub(crate) struct Proved(HandshakeState);

/// The side of the Mac: hear whether the client has the key.
pub(crate) fn hear(io: &mut impl Read, key: &[u8; 32], preamble: &[u8]) -> Result<Proved, Failure> {
    let mut noise = builder(key, preamble).and_then(Builder::build_responder).map_err(broken)?;
    hear_one(&mut noise, io)?;
    Ok(Proved(noise))
}

impl Proved {
    pub(crate) fn answer(mut self, io: &mut impl Write) -> Result<(Sealer, Opener), Failure> {
        say(&mut self.0, io)?;
        done(self.0)
    }
}

/// Tell a client that its key is not the one.
pub(crate) fn refuse(io: &mut impl Write) -> io::Result<()> {
    frame::write(io, &[])
}
