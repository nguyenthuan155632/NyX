//! Why something did not work, so that the app can say what to do about it.
//!
//! As JSON each is an object with the `kind`, and for some a `text`:
//! `{"kind":"wrong_code"}`, `{"kind":"other","text":"…"}`.

use std::fmt;
use std::io::{self, ErrorKind};

use serde::{Deserialize, Serialize};

/// Why a phone was not paired.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "text", rename_all = "snake_case")]
pub enum PairError {
    /// Nothing at any of the addresses speaks this protocol.
    NotAnswering,
    /// The Mac answers, and does not show a code.
    PairingNotOpen,
    /// Not the code that the Mac shows now.
    WrongCode,
    /// The Mac has another version of the protocol.
    Version,
    /// The Mac has as many connections as it takes. Try again shortly.
    Busy,
    Other(String),
}

/// Why there is no session.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "text", rename_all = "snake_case")]
pub enum ConnectError {
    /// The Mac is off, asleep, elsewhere, or NyX does not run.
    NotAnswering,
    /// The Mac does not know this phone any more. It has to be paired again.
    Unpaired,
    /// The Mac has another version of the protocol.
    Version,
    /// The Mac has as many connections as it takes. Try again shortly.
    Busy,
    Other(String),
}

/// Why a request came to nothing.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", content = "text", rename_all = "snake_case")]
pub enum RequestError {
    /// The session ended, and why.
    Closed(String),
    /// No reply came in time. The Mac may still do what was asked.
    TimedOut,
    /// It was not sent: it is too long, or too much waits to be sent already.
    NotSent(String),
    /// The Mac did not do it, and why. [`Session::request`](crate::Session::request)
    /// has the [`Reply`](crate::Reply) instead.
    Refused(String),
}

impl fmt::Display for PairError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            PairError::NotAnswering => "the Mac does not answer",
            PairError::PairingNotOpen => "pairing is not open on the Mac",
            PairError::WrongCode => "this is not the code that the Mac shows",
            PairError::Version => VERSION,
            PairError::Busy => BUSY,
            PairError::Other(why) => why,
        })
    }
}

impl fmt::Display for ConnectError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            ConnectError::NotAnswering => "the Mac does not answer",
            ConnectError::Unpaired => "this phone is not paired with the Mac any more",
            ConnectError::Version => VERSION,
            ConnectError::Busy => BUSY,
            ConnectError::Other(why) => why,
        })
    }
}

impl fmt::Display for RequestError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            RequestError::Closed(why) | RequestError::NotSent(why) | RequestError::Refused(why) => why,
            RequestError::TimedOut => "the Mac did not reply in time",
        })
    }
}

const VERSION: &str = "NyX on the Mac and this app do not have the same version of the remote";
const BUSY: &str = "the Mac has too many connections";

impl std::error::Error for PairError {}
impl std::error::Error for ConnectError {}
impl std::error::Error for RequestError {}

/// Losing the connection once the Mac answered. One that takes too long to go
/// on is as good as one that does not answer.
impl From<io::Error> for PairError {
    fn from(error: io::Error) -> Self {
        if error.kind() == ErrorKind::TimedOut { PairError::NotAnswering } else { PairError::Other(lost(&error)) }
    }
}

impl From<io::Error> for ConnectError {
    fn from(error: io::Error) -> Self {
        if error.kind() == ErrorKind::TimedOut { ConnectError::NotAnswering } else { ConnectError::Other(lost(&error)) }
    }
}

/// How a connection ended, in words.
pub(crate) fn lost(error: &io::Error) -> String {
    match error.kind() {
        ErrorKind::UnexpectedEof | ErrorKind::ConnectionReset | ErrorKind::BrokenPipe | ErrorKind::ConnectionAborted => "the Mac closed the connection".into(),
        ErrorKind::TimedOut | ErrorKind::WouldBlock => "the Mac went silent".into(),
        _ => format!("the connection to the Mac was lost: {error}"),
    }
}
