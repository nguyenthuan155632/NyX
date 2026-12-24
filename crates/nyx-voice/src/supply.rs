//! Watches that sound keeps coming. An input device can be changed or taken
//! away, and the only sign of it is silence of another kind: no sound at all.

use std::time::{Duration, Instant};

/// Sound comes about ten times a second. Without any for this long, the
/// microphone is started anew.
const DRY: Duration = Duration::from_secs(1);
/// The same after a start: a Bluetooth microphone may take a while at first.
const DRY_AT_FIRST: Duration = Duration::from_secs(2);
/// A microphone that brought nothing for this long since it was first started
/// does not work, as far as the person can tell.
const NEVER_HEARD: Duration = Duration::from_secs(1);
/// From a start that failed to the next: devices are still changing places.
const RETRY: Duration = Duration::from_secs(2);
/// Starts in a row that may bring no sound.
const MAX_STARTS: u32 = 3;

#[derive(Debug, PartialEq)]
pub enum Due {
    Nothing,
    Restart,
    /// It was tried often enough.
    GiveUp(String),
}

pub struct Supply {
    /// The first start, until there is sound.
    waiting_from: Option<Instant>,
    /// The last sound, or the last start.
    since: Instant,
    /// Starts since there was sound.
    starts: u32,
    /// Why the last start failed, if it did.
    error: Option<String>,
}

impl Supply {
    pub fn new(now: Instant) -> Supply {
        Supply { waiting_from: Some(now), since: now, starts: 0, error: None }
    }

    /// The microphone was started, or could not be.
    pub fn started(&mut self, now: Instant, error: Option<String>) {
        if self.starts == 0 && self.waiting_from.is_some() {
            self.waiting_from = Some(now);
        }
        self.since = now;
        self.starts += 1;
        self.error = error;
    }

    pub fn sound(&mut self, now: Instant) {
        *self = Supply { waiting_from: None, ..Supply::new(now) };
    }

    pub fn due(&self, now: Instant) -> Due {
        let limit = match (&self.error, self.starts) {
            (Some(_), _) => RETRY,
            (None, 0) => DRY,
            (None, _) => DRY_AT_FIRST,
        };
        if now.saturating_duration_since(self.since) < limit {
            Due::Nothing
        } else if self.starts < MAX_STARTS {
            Due::Restart
        } else {
            Due::GiveUp(self.fault())
        }
    }

    /// What is wrong, when there never was any sound though there should be.
    pub fn never_heard(&self, now: Instant) -> Option<String> {
        let from = self.waiting_from?;
        (now.saturating_duration_since(from) >= NEVER_HEARD).then(|| self.fault())
    }

    fn fault(&self) -> String {
        self.error.clone().unwrap_or_else(|| "no sound comes from the microphone".into())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn secs(n: u64) -> Duration {
        Duration::from_secs(n)
    }

    #[test]
    fn sound_that_dries_up_is_started_anew() {
        let now = Instant::now();
        let mut supply = Supply::new(now);
        supply.started(now, None);
        assert_eq!(supply.due(now + secs(1)), Due::Nothing);
        assert_eq!(supply.due(now + secs(2)), Due::Restart);
        supply.sound(now + secs(3));
        assert_eq!(supply.due(now + Duration::from_millis(3999)), Due::Nothing);
        assert_eq!(supply.due(now + secs(4)), Due::Restart);
    }

    #[test]
    fn a_failed_start_is_tried_again() {
        let now = Instant::now();
        let mut supply = Supply::new(now);
        for n in 1..3 {
            supply.started(now + secs(2 * n), Some("gone".into()));
            assert_eq!(supply.due(now + secs(2 * n + 1)), Due::Nothing);
            assert_eq!(supply.due(now + secs(2 * n + 2)), Due::Restart);
        }
        supply.started(now + secs(6), Some("gone".into()));
        assert_eq!(supply.due(now + secs(8)), Due::GiveUp("gone".into()));
        // Sound makes up for all of it.
        supply.sound(now + secs(8));
        assert_eq!(supply.due(now + secs(9)), Due::Restart);
    }

    #[test]
    fn starts_without_sound_do_not_go_on_forever() {
        let now = Instant::now();
        let mut supply = Supply::new(now);
        for _ in 0..MAX_STARTS {
            supply.started(now, None);
        }
        assert!(matches!(supply.due(now + secs(4)), Due::GiveUp(_)));
    }

    #[test]
    fn a_microphone_that_never_brings_sound() {
        let now = Instant::now();
        let mut supply = Supply::new(now);
        // The time before the first start (the question of macOS) is not its
        // fault, a later start does not count from zero again.
        supply.started(now + secs(9), None);
        assert_eq!(supply.never_heard(now + Duration::from_millis(9900)), None);
        supply.started(now + secs(11), None);
        assert!(supply.never_heard(now + secs(11)).is_some());
        supply.sound(now + secs(12));
        supply.started(now + secs(14), None);
        assert_eq!(supply.never_heard(now + secs(20)), None);
    }
}
