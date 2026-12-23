//! What can go wrong between this process and the browser.

use std::fmt;
use std::time::Duration;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Error {
    /// No installed browser was found, or the given one does not exist.
    NoBrowser(String),
    /// The browser could not be started.
    Launch(String),
    /// The connection is gone: the browser quit, crashed or was closed.
    /// Every call and event stream ends with this from then on.
    Closed(String),
    /// The browser did not answer (or take the message) in time.
    Timeout { what: String, after: Duration },
    /// The browser refused a call.
    Protocol { method: String, message: String },
    /// A message or image that could not be read.
    Bad(String),
}

pub type Result<T> = std::result::Result<T, Error>;

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Error::NoBrowser(why) => write!(f, "no browser: {why}"),
            Error::Launch(why) => write!(f, "could not start the browser: {why}"),
            Error::Closed(why) => write!(f, "the browser is gone: {why}"),
            Error::Timeout { what, after } => {
                write!(f, "{what} had no answer after {} ms", after.as_millis())
            }
            Error::Protocol { method, message } => write!(f, "{method}: {message}"),
            Error::Bad(why) => write!(f, "unreadable data: {why}"),
        }
    }
}

impl std::error::Error for Error {}
