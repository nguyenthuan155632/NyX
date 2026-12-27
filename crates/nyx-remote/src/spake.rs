//! From the short code to a key that cannot be guessed: SPAKE2.
//!
//! Each side sends one message, and both get the same key only when they had
//! the same code. Whoever listens learns nothing to try codes on. Whoever
//! takes part has tried one code, and only the handshake that uses the key
//! says whether it was right: that is why the server hears the phone's half of
//! that first.

use hkdf::Hkdf;
use sha2::Sha256;
use spake2::{Ed25519Group, Identity, Password, Spake2};

const PHONE: &[u8] = b"nyx-remote phone";
const MAC: &[u8] = b"nyx-remote mac";
const SALT: &[u8] = b"nyx-remote pairing 1";
const INFO: &[u8] = b"noise psk";

/// One side that sent its message and waits for the other's.
pub(crate) struct Exchange(Spake2<Ed25519Group>);

/// The side of the phone, and what it sends. `code` is as
/// [`normalize`](crate::code::normalize) makes it, on both sides.
pub(crate) fn phone(code: &str) -> (Exchange, Vec<u8>) {
    let (state, message) = Spake2::start_a(&Password::new(code), &Identity::new(PHONE), &Identity::new(MAC));
    (Exchange(state), message)
}

/// The side of the Mac, and what it sends.
pub(crate) fn mac(code: &str) -> (Exchange, Vec<u8>) {
    let (state, message) = Spake2::start_b(&Password::new(code), &Identity::new(PHONE), &Identity::new(MAC));
    (Exchange(state), message)
}

impl Exchange {
    /// The key for the handshake. `None` when `theirs` is no message of this
    /// exchange; with another code it is just another key.
    pub(crate) fn key(self, theirs: &[u8]) -> Option<[u8; 32]> {
        let shared = self.0.finish(theirs).ok()?;
        let mut key = [0; 32];
        Hkdf::<Sha256>::new(Some(SALT), &shared).expand(INFO, &mut key).ok()?;
        Some(key)
    }
}
