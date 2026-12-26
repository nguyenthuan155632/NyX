//! The clock of the day, which says what came first: of the attempts of all
//! runs, and of these and what the person did. An `Instant` does not, as it
//! stands still while the Mac sleeps. It says how long something took.

use std::time::SystemTime;

#[derive(Debug, Default)]
pub struct Clock {
    /// What it said last.
    last: u64,
    /// What it says in a test.
    #[cfg(test)]
    pub set: Option<u64>,
}

impl Clock {
    /// The time in ms since 1970. It is never before what was said last, also when
    /// somebody set the clock back: what comes later is not told to be earlier.
    pub fn now(&mut self) -> u64 {
        self.last = self.last.max(self.read());
        self.last
    }

    fn read(&self) -> u64 {
        #[cfg(test)]
        if let Some(set) = self.set {
            return set;
        }
        SystemTime::now().duration_since(SystemTime::UNIX_EPOCH).map_or(0, |t| t.as_millis() as u64)
    }
}
