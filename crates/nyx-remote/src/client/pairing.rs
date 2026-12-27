//! Pairing this phone with a Mac.

use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use super::dial::dial;
use super::error::PairError;
use super::session::Credentials;
use crate::code;
use crate::frame;
use crate::id::{DeviceId, Key};
use crate::noise::{self, Failure};
use crate::preamble::{Purpose, Status};
use crate::spake;
use crate::timed::Timed;
use crate::wire::{self, Admission, Introduction};

/// What a phone keeps of a Mac it is paired with. `key` is a secret.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Paired {
    pub device_id: DeviceId,
    pub key: Key,
    pub mac_name: String,
    /// The address where the Mac answered.
    pub addr: String,
}

impl Paired {
    pub fn credentials(&self) -> Credentials {
        Credentials { device_id: self.device_id, key: self.key.clone() }
    }
}

/// Pair this phone, which calls itself `device_name`, with the Mac that shows
/// `code`. `addrs` are its addresses as `host:port`: they are tried in this
/// order, and the first where a Mac answers is the one, whatever it says. All
/// of it takes `timeout` at most.
///
/// Each call is one try at the code, and the third that is wrong makes the Mac
/// show another. What cannot be a code at all is not sent.
pub fn pair(addrs: &[String], code: &str, device_name: &str, timeout: Duration) -> Result<Paired, PairError> {
    let code = code::normalize(code).ok_or(PairError::WrongCode)?;
    let until = Instant::now() + timeout;
    let answer = dial(addrs, &Purpose::Pair, until).ok_or(PairError::NotAnswering)?;
    match answer.status {
        Status::Ok => {}
        Status::PairingNotOpen => return Err(PairError::PairingNotOpen),
        Status::Busy => return Err(PairError::Busy),
        Status::Version => return Err(PairError::Version),
        Status::UnknownDevice => return Err(PairError::Other("the Mac took this for a phone that it knew".into())),
    }
    match introduce(&mut Timed::new(&answer.stream, until), &code, device_name)? {
        Admission::Paired { device, key, mac } => Ok(Paired { device_id: device, key, mac_name: mac, addr: answer.addr }),
        Admission::Refused { error } => Err(PairError::Other(error)),
    }
}

fn introduce(io: &mut Timed, code: &str, name: &str) -> Result<Admission, PairError> {
    let (exchange, ours) = spake::phone(code);
    frame::write(io, &ours)?;
    let mut theirs = Vec::new();
    frame::read(io, &mut theirs)?;
    let key = exchange.key(&theirs).ok_or(PairError::WrongCode)?;
    let (mut sealer, mut opener) = noise::call(io, &key, &Purpose::Pair.preamble()).map_err(|failure| match failure {
        Failure::Key => PairError::WrongCode,
        Failure::Io(error) => error.into(),
    })?;
    sealer.send(io, &wire::bytes(&Introduction::Pair { name: name.into() }))?;
    let admission = opener.message(|body| frame::read(io, body))?;
    serde_json::from_slice(&admission).map_err(|error| PairError::Other(format!("the Mac answered something else: {error}")))
}
