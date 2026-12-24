//! What a session is asked for, and what it tells.

use std::fmt;
use std::time::Duration;

use crate::protocol::{Model, Segments};

#[derive(Clone, Debug)]
pub struct Options {
    pub model: Model,
    /// A language code such as `vi`; `None` lets the service find out.
    pub language: Option<String>,
    /// What makes the text of a segment final.
    pub segments: Segments,
    /// Stops by itself after this long without words: silence is billed too,
    /// and nobody wants a microphone left on.
    pub idle: Duration,
}

impl Default for Options {
    fn default() -> Options {
        Options {
            model: Model::default(),
            language: None,
            segments: Segments::Pause(Duration::from_millis(800)),
            idle: Duration::from_secs(60),
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The service is ready. What was said since the microphone went on, up
    /// to five seconds, is not lost.
    Listening,
    /// The text of the running segment so far, in place of the one before.
    /// Empty when there is none after all.
    Partial(String),
    /// The final text of the segment, in place of its partial text. Can be
    /// empty, also after partial text: the service has dropped that then.
    Committed(String),
    /// How loud it is, 0 to 1, about ten times a second.
    Level(f32),
    /// Something the service wants known; the session goes on.
    Warning(String),
    /// The session is over and the microphone off. Always the last event.
    Stopped(Reason),
}

/// Why a session is over. `Display` has words for the person.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reason {
    /// The app asked for it.
    Asked,
    NoKey,
    MicDenied,
    /// The app asked for it before the person had said whether NyX may listen:
    /// the question of macOS takes the keys, which ends a key held to talk.
    MicUnasked,
    /// There is no microphone, or it does not work.
    Mic(String),
    Network(String),
    /// The service ended it; `kind` is its own name for the error.
    Server { kind: String, text: String },
    /// There were no words for a while.
    Idle,
}

impl fmt::Display for Reason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Reason::Asked => write!(f, "stopped"),
            Reason::NoKey => write!(f, "no key: ELEVENLABS_API_KEY is not set in your login shell"),
            Reason::MicDenied => write!(
                f,
                "Microphone access is off for NyX: \
                 System Settings > Privacy & Security > Microphone"
            ),
            Reason::MicUnasked => {
                write!(f, "allow NyX the microphone when macOS asks, then start voice again")
            }
            Reason::Mic(why) => write!(f, "{why}"),
            Reason::Network(why) => write!(f, "connection lost: {why}"),
            Reason::Server { kind, text } if text.is_empty() => write!(f, "{kind}"),
            Reason::Server { kind, text } => write!(f, "{text} ({kind})"),
            Reason::Idle => write!(f, "stopped: nothing was said for a while"),
        }
    }
}
