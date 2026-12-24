//! Listens to the microphone and turns speech into text while it is spoken,
//! with ElevenLabs' realtime speech-to-text service.
//!
//! The parts:
//!
//! - [`Session`] is the whole of it: a thread that listens, and a callback
//!   that gets the text.
//! - [`Key`] finds the key of the service in the environment or the login
//!   shell, and never shows it.
//! - [`source`] is where the sound comes from: the microphone, or a file in
//!   the `transcribe` example.
//! - [`protocol`] has the messages to and from the service.
//! - `mic`, `engine`, `socket` and `objc` call macOS: `AVAudioEngine` (partly
//!   in Objective-C, which can catch its exceptions), `NSURLSession`, and the
//!   strings and errors of both.
//! - `flow` decides what a session does next, and `supply` when to start the
//!   microphone anew; `audio`, `buffer` and `base64` get the sound ready. All of these are plain logic, tested without
//!   a microphone or a network.
//!
//! ```no_run
//! use nyx_voice::{Event, Key, Options, Session};
//!
//! let session = Session::start(Options::default(), Key::find, |event| match event {
//!     Event::Partial(text) => println!("... {text}"),
//!     Event::Committed(text) => println!("{text}"),
//!     Event::Stopped(why) => println!("stopped: {why}"),
//!     _ => {}
//! });
//! // Later: the microphone goes off, and the last words still come.
//! session.finish();
//! ```

mod audio;
mod base64;
mod buffer;
mod engine;
mod event;
mod flow;
#[cfg(test)]
mod flow_tests;
mod key;
mod mic;
mod objc;
pub mod protocol;
mod session;
#[cfg(test)]
mod session_tests;
mod socket;
#[cfg(test)]
mod socket_tests;
pub mod source;
mod supply;

pub use event::{Event, Options, Reason};
pub use key::Key;
pub use protocol::{Model, Segments};
pub use session::Session;
