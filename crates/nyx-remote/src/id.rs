//! What a paired phone is known by: its id, and the key it proves itself with.

use std::fmt;

use serde::{Deserialize, Serialize};

use crate::sync;

/// The id of a paired device. No secret: it is sent in the clear as a phone
/// connects, so that the Mac knows which key to expect.
#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct DeviceId(pub(crate) [u8; DeviceId::LENGTH]);

impl DeviceId {
    pub(crate) const LENGTH: usize = 16;

    pub(crate) fn fresh() -> Self {
        Self(sync::random())
    }
}

/// The key of a paired device, a secret of the phone and the Mac. `Debug`
/// does not print it; as JSON it is there in full, for the phone to keep.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Key(pub(crate) [u8; Key::LENGTH]);

impl Key {
    pub(crate) const LENGTH: usize = 32;

    pub(crate) fn fresh() -> Self {
        Self(sync::random())
    }
}

impl fmt::Display for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&hex(&self.0))
    }
}

impl fmt::Debug for DeviceId {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "DeviceId({self})")
    }
}

impl fmt::Debug for Key {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Key(…)")
    }
}

impl From<DeviceId> for String {
    fn from(id: DeviceId) -> String {
        hex(&id.0)
    }
}

impl From<Key> for String {
    fn from(key: Key) -> String {
        hex(&key.0)
    }
}

impl TryFrom<String> for DeviceId {
    type Error = String;

    fn try_from(text: String) -> Result<Self, String> {
        unhex(&text).map(Self).ok_or_else(|| "the id of a device is 32 hexadecimal digits".into())
    }
}

impl TryFrom<String> for Key {
    type Error = String;

    /// The text is not in the error: it may be most of a key.
    fn try_from(text: String) -> Result<Self, String> {
        unhex(&text).map(Self).ok_or_else(|| "the key of a device is 64 hexadecimal digits".into())
    }
}

impl std::str::FromStr for DeviceId {
    type Err = String;

    fn from_str(text: &str) -> Result<Self, String> {
        text.to_owned().try_into()
    }
}

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex<const N: usize>(text: &str) -> Option<[u8; N]> {
    if text.len() != 2 * N || !text.bytes().all(|b| b.is_ascii_hexdigit()) {
        return None;
    }
    let mut bytes = [0; N];
    for (i, byte) in bytes.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&text[2 * i..2 * i + 2], 16).ok()?;
    }
    Some(bytes)
}
