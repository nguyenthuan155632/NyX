//! What everything after the status byte is sent in: `u16` length, big-endian,
//! and that many bytes. A length needs no check, as the longest there is fits
//! a Noise message.

use std::io::{self, Read, Write};

/// Most bytes in a frame, which is the most a Noise message has.
pub(crate) const MAX_FRAME: usize = u16::MAX as usize;

/// Send `body`, in one write.
pub(crate) fn write(to: &mut impl Write, body: &[u8]) -> io::Result<()> {
    let length = u16::try_from(body.len()).map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "too long for a frame"))?;
    let mut bytes = Vec::with_capacity(2 + body.len());
    bytes.extend(length.to_be_bytes());
    bytes.extend(body);
    to.write_all(&bytes)
}

/// Read a frame into `body`, in place of what is there.
pub(crate) fn read(from: &mut impl Read, body: &mut Vec<u8>) -> io::Result<()> {
    let mut length = [0; 2];
    from.read_exact(&mut length)?;
    body.resize(usize::from(u16::from_be_bytes(length)), 0);
    from.read_exact(body)
}
