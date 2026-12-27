//! What is said before anything is encrypted: what the client wants, and one
//! byte that says whether it may.

use std::io::{self, Read};

use crate::id::DeviceId;
use crate::limits::PROTOCOL;

const MAGIC: [u8; 4] = *b"NYXR";
const PAIR: u8 = 1;
const SESSION: u8 = 2;

/// What a connection is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    Pair,
    Session(DeviceId),
}

impl Purpose {
    /// The preamble. The handshake that follows binds these bytes, so a
    /// connection where somebody changed them comes to nothing.
    pub(crate) fn preamble(&self) -> Vec<u8> {
        let mut bytes = MAGIC.to_vec();
        bytes.push(PROTOCOL);
        match self {
            Purpose::Pair => bytes.push(PAIR),
            Purpose::Session(device) => {
                bytes.push(SESSION);
                bytes.extend(device.0);
            }
        }
        bytes
    }
}

/// Why a preamble was not taken.
#[derive(Debug)]
pub(crate) enum Unread {
    /// Not a client of this protocol, or gone. It gets no answer.
    Stranger,
    /// A client of another version.
    Version,
}

impl From<io::Error> for Unread {
    fn from(_: io::Error) -> Self {
        Unread::Stranger
    }
}

/// Read a preamble. The version comes before all that a later one may change.
pub(crate) fn read(from: &mut impl Read) -> Result<Purpose, Unread> {
    let mut start = [0; 5];
    from.read_exact(&mut start)?;
    if start[..4] != MAGIC {
        return Err(Unread::Stranger);
    }
    if start[4] != PROTOCOL {
        return Err(Unread::Version);
    }
    let mut kind = [0];
    from.read_exact(&mut kind)?;
    match kind[0] {
        PAIR => Ok(Purpose::Pair),
        SESSION => {
            let mut device = [0; DeviceId::LENGTH];
            from.read_exact(&mut device)?;
            Ok(Purpose::Session(DeviceId(device)))
        }
        _ => Err(Unread::Stranger),
    }
}

/// The byte that answers a preamble.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u8)]
pub(crate) enum Status {
    /// The handshake follows.
    Ok = 0,
    PairingNotOpen = 1,
    UnknownDevice = 2,
    Busy = 3,
    Version = 4,
}

impl Status {
    pub(crate) fn from_byte(byte: u8) -> Option<Self> {
        [Status::Ok, Status::PairingNotOpen, Status::UnknownDevice, Status::Busy, Status::Version].into_iter().find(|s| *s as u8 == byte)
    }
}
