//! The pairing code: which one is good, and when it is not any more.
//!
//! There is a code only while pairing is open, and one at a time. It is good
//! until its time is up, one phone was paired with it, it was tried wrong
//! [`MAX_FAILURES`] times or pairing is closed. What counts is whether it is
//! still the one when a phone proves that it has it: a code that went while a
//! phone was at it is a wrong one.

use std::time::{Duration, SystemTime};

use crate::code;
use crate::limits::MAX_FAILURES;

/// The code to show, and when there is another.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Pairing {
    pub code: String,
    pub expires: SystemTime,
}

pub(crate) struct Book {
    life: Duration,
    open: Option<Open>,
    /// How many codes there were, so that each has a number of its own.
    codes: u64,
    changed: bool,
}

struct Open {
    pairing: Pairing,
    number: u64,
    failures: u32,
}

/// A phone that tries the code there was as it came.
pub(crate) struct Attempt {
    pub code: String,
    number: u64,
}

impl Book {
    pub(crate) fn new(life: Duration) -> Self {
        Self { life, open: None, codes: 0, changed: false }
    }

    /// Make another code when the time of this one is up. Everything else
    /// here goes by the code there is, so this comes first.
    pub(crate) fn refresh(&mut self, now: SystemTime) {
        // A clock that was set back would keep a code for longer than it has.
        let good = |open: &Open| open.pairing.expires.duration_since(now).is_ok_and(|left| !left.is_zero() && left <= self.life);
        if self.open.as_ref().is_some_and(|open| !good(open)) {
            self.replace(now);
        }
    }

    pub(crate) fn open(&mut self, now: SystemTime) -> Pairing {
        self.open.get_or_insert_with(|| fresh(&mut self.codes, now + self.life)).pairing.clone()
    }

    pub(crate) fn close(&mut self) {
        self.open = None;
    }

    pub(crate) fn pairing(&self) -> Option<Pairing> {
        self.open.as_ref().map(|open| open.pairing.clone())
    }

    /// How long the code is still good.
    pub(crate) fn left(&self, now: SystemTime) -> Option<Duration> {
        self.open.as_ref().map(|open| open.pairing.expires.duration_since(now).unwrap_or_default())
    }

    /// Begin to pair a phone. `None` while pairing is not open.
    pub(crate) fn attempt(&self) -> Option<Attempt> {
        self.open.as_ref().map(|open| Attempt { code: open.pairing.code.clone(), number: open.number })
    }

    /// A phone showed whether it has the code of `attempt`. Whether it is let
    /// in; if so the code is used, and there is another.
    pub(crate) fn settle(&mut self, attempt: &Attempt, proved: bool, now: SystemTime) -> bool {
        let Some(open) = self.open.as_mut().filter(|open| open.number == attempt.number) else {
            return false;
        };
        if !proved {
            open.failures += 1;
        }
        if proved || open.failures >= MAX_FAILURES {
            self.replace(now);
        }
        proved
    }

    /// Whether there is another code since this was last asked.
    pub(crate) fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.changed)
    }

    fn replace(&mut self, now: SystemTime) {
        self.open = Some(fresh(&mut self.codes, now + self.life));
        self.changed = true;
    }
}

fn fresh(codes: &mut u64, expires: SystemTime) -> Open {
    *codes += 1;
    Open { pairing: Pairing { code: code::fresh(), expires }, number: *codes, failures: 0 }
}
