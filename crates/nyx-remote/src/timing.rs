//! How long everything may take, and the clock that the pairing code goes by.
//! Only tests use others than [`Timing::default`].

use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// Where the time of day comes from.
pub(crate) trait Clock: Send + Sync {
    fn now(&self) -> SystemTime;
}

/// The clock of the system.
pub(crate) struct Wall;

impl Clock for Wall {
    fn now(&self) -> SystemTime {
        SystemTime::now()
    }
}

#[derive(Clone)]
pub(crate) struct Timing {
    pub clock: Arc<dyn Clock>,
    /// How long a pairing code is good for.
    pub code: Duration,
    /// All that a peer has to say before it is known, together.
    pub handshake: Duration,
    /// How long a peer may be silent.
    pub silence: Duration,
    /// How long a phone sends nothing before it sends a `ping`.
    pub ping: Duration,
    /// The least time between two looks at the workspace.
    pub gap: Duration,
    /// How long after a look at the workspace that failed the next one is.
    pub retry: Duration,
    /// The least time between two looks at the screen of one pane.
    pub frame: Duration,
    /// The least time between two shots of what a phone looks at.
    pub look: Duration,
    /// How long an upload is kept of which nothing more comes.
    pub upload: Duration,
    /// How long a phone that was paired may take to come for the first time.
    pub awaits: Duration,
    /// How long a peer that is turned away has to take the answer.
    pub refusal: Duration,
    /// How long `stop` waits for calls to the host that are under way.
    pub stop: Duration,
}

impl Default for Timing {
    fn default() -> Self {
        Self {
            clock: Arc::new(Wall),
            code: Duration::from_secs(120),
            handshake: Duration::from_secs(10),
            silence: Duration::from_secs(45),
            ping: Duration::from_secs(15),
            gap: Duration::from_millis(200),
            retry: Duration::from_secs(1),
            frame: Duration::from_millis(33),
            look: Duration::from_millis(500),
            upload: Duration::from_secs(30),
            awaits: Duration::from_secs(600),
            refusal: Duration::from_millis(250),
            stop: Duration::from_secs(1),
        }
    }
}
