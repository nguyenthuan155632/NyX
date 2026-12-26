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
    /// The time in ms since 1970. It is always after what was said last, also within
    /// one ms or when somebody set the clock back: what comes later is told to be later.
    pub fn now(&mut self) -> u64 {
        self.last = self.read().max(self.last + 1);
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_comes_later_is_told_to_be_later() {
        let mut clock = Clock { set: Some(1000), ..Clock::default() };
        assert_eq!([clock.now(), clock.now()], [1000, 1001]);
        // Somebody sets it back, and it comes to where it was again.
        clock.set = Some(5);
        assert_eq!([clock.now(), clock.now()], [1002, 1003]);
        clock.set = Some(2000);
        assert_eq!(clock.now(), 2000);
    }
}
