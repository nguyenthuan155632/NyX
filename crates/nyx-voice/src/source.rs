//! Where the sound comes from: the microphone, or a stand-in for it.

use std::sync::mpsc::Sender;

use crate::session::Msg;

/// Something to listen to. It is made, used and dropped on the session's
/// own thread, and none of its calls may block for long.
pub trait Source {
    /// Whether we may listen; `None` when the person has not been asked yet.
    fn allowed(&self) -> Option<bool>;

    /// Asks the person. The answer may come on any thread, at any time.
    fn ask(&self, answer: Box<dyn Fn(bool) + Send>);

    /// Begins to hand sound to `feed`, and says at which sample rate. Called
    /// again when the sound dried up; the rate may be another one then.
    fn start(&mut self, feed: Feed) -> Result<u32, String>;

    /// Ends the sound; may be called when there is none. Dropping the source
    /// must do the same.
    fn stop(&mut self);
}

/// Takes the sound to the session. It never blocks, so the thread that
/// records may call it.
#[derive(Clone)]
pub struct Feed(pub(crate) Sender<Msg>);

impl Feed {
    /// One channel at the rate that [`Source::start`] gave.
    pub fn push(&self, samples: Vec<i16>) {
        self.send(samples, None);
    }

    /// The same at a rate that may be another one: a device can change it
    /// while it is started.
    pub fn push_at(&self, samples: Vec<i16>, rate: u32) {
        self.send(samples, Some(rate));
    }

    fn send(&self, samples: Vec<i16>, rate: Option<u32>) {
        // Nobody listens any more once the session is over.
        let _ = self.0.send(Msg::Sound { samples, rate });
    }
}
