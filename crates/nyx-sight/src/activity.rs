//! What each tile has been doing, to tell news from noise.
//!
//! A tile that keeps changing is not worth reporting until it stops. How
//! long it must be quiet to count as stopped depends on its own rhythm: a
//! spinner that moves at every frame has stopped after a few frames without
//! change, a clock only when it misses a second.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Changes further back than this no longer say anything about a tile.
pub(crate) const MEMORY: Duration = Duration::from_secs(6);
/// The longest quiet ever asked for.
const LONGEST: Duration = Duration::from_millis(1500);
/// A tile this long in motion no longer keeps other tiles waiting.
const TRANSITION: Duration = Duration::from_secs(1);
/// Changed samples up to which a change may be a text caret.
pub(crate) const CARET: u32 = 3 * 128;
/// Changes within [`MEMORY`] that make a rhythm. Fewer, and they are more
/// likely someone's doing, each worth knowing at once.
const RHYTHM: usize = 5;
/// Changes within [`MEMORY`] that make an animation. A caret, or someone
/// typing, does not come to as many.
const RESTLESS: usize = 20;

/// Changes and states remembered. At 60 frames a second this many changes
/// span the longest quiet, so that a slow turn's pause is not forgotten
/// before it comes round again.
const CHANGES: usize = 96;
const STATES: usize = 32;

#[derive(Debug, Clone, Copy)]
struct Change {
    at: Instant,
    /// Whether the tile had not looked like this a moment ago.
    new: bool,
}

/// Something waiting to be sent, and how long it may be kept waiting. The
/// limit doubles each time it runs out, so that an endless animation is
/// shown less and less often, but never not at all.
#[derive(Debug, Clone, Copy)]
pub(crate) struct Hold {
    pub since: Option<Instant>,
    limit: Duration,
}

impl Hold {
    pub fn new(limit: Duration) -> Hold {
        Hold { since: None, limit }
    }

    /// Starts waiting at `now` unless it is already.
    pub fn begin(&mut self, now: Instant) {
        self.since.get_or_insert(now);
    }

    pub fn expires(&self) -> Option<Instant> {
        self.since.map(|s| s + self.limit)
    }

    /// Back to the first limit; what waits keeps waiting.
    pub fn renew(&mut self, limit: Duration) {
        self.limit = limit;
    }

    /// Sent because the limit ran out.
    pub fn expired(&mut self, most: Duration) {
        self.since = None;
        self.limit = (self.limit * 2).min(most.max(self.limit));
    }
}

/// The recent past of one tile.
#[derive(Debug, Clone)]
pub(crate) struct Activity {
    /// The latest changes, newest last.
    changes: VecDeque<Change>,
    /// Hashes of the latest different states, newest last.
    states: VecDeque<u64>,
    /// When the present run of changes began.
    began: Option<Instant>,
    /// Quiet time it takes for the latest change to count as finished.
    quiet: Duration,
    /// Part of an animation. One reaches over several tiles, and some of
    /// them rest at times while the others move; they have only stopped when
    /// all have.
    restless: bool,
    pub hold: Hold,
}

impl Activity {
    pub fn new(limit: Duration) -> Activity {
        Activity {
            changes: VecDeque::new(),
            states: VecDeque::new(),
            began: None,
            quiet: Duration::ZERO,
            restless: false,
            hold: Hold::new(limit),
        }
    }

    /// The tile changed from the state hashed `before` to `after`, in this
    /// many samples. `quiet` is how long an unsuspicious tile must rest, and
    /// `limit` how long a restless one is held back at first.
    pub fn changed(
        &mut self,
        now: Instant,
        (before, after): (u64, u64),
        samples: u32,
        quiet: Duration,
        limit: Duration,
    ) {
        if self.last().is_none_or(|last| now - last > MEMORY) {
            // Long quiet: what it did before does not count any more.
            self.changes.clear();
            self.states.clear();
            self.hold.renew(limit);
            self.began = Some(now);
        }
        if self.states.is_empty() {
            self.states.push_back(before);
        }
        let known = self.states.iter().position(|&s| s == after);
        if let Some(i) = known {
            self.states.remove(i);
        } else if self.states.len() == STATES {
            self.states.pop_front();
        }
        self.states.push_back(after);
        if self.changes.len() == CHANGES {
            self.changes.pop_front();
        }
        self.changes.push_back(Change {
            at: now,
            new: known.is_none(),
        });
        let recent = |c: &&Change| now - c.at <= MEMORY;
        self.restless = self.changes.iter().rev().take_while(recent).count() >= RESTLESS;
        self.quiet = self.rhythm(samples).max(quiet);
    }

    pub fn last(&self) -> Option<Instant> {
        self.changes.back().map(|c| c.at)
    }

    /// When the tile will have been quiet long enough to be reported, if it
    /// does not change again.
    pub fn settles(&self) -> Option<Instant> {
        Some(self.last()? + self.quiet)
    }

    /// Whether it is part of an animation that may still be going on.
    pub fn is_restless(&self, now: Instant) -> bool {
        self.restless && self.last().is_some_and(|last| now - last <= MEMORY)
    }

    /// The quiet that would break the rhythm the tile has been changing in;
    /// zero if it has none.
    fn rhythm(&self, samples: u32) -> Duration {
        let Some(last) = self.changes.back() else {
            return Duration::ZERO;
        };
        // Something new beside a blinking caret is news, however long the
        // caret has been blinking; so its rhythm is that of new things only.
        let mut count = 0;
        let mut longest = Duration::ZERO;
        let mut later = last.at;
        for change in self.changes.iter().rev() {
            if last.at - change.at > MEMORY {
                break;
            }
            if last.new && !change.new && !self.restless {
                continue;
            }
            longest = longest.max(later - change.at);
            later = change.at;
            count += 1;
        }
        let caret = !last.new && samples <= CARET && count >= 2;
        if count >= RHYTHM || caret {
            (longest * 3 / 2).min(LONGEST)
        } else {
            Duration::ZERO
        }
    }

    /// Whether it has been moving for longer than something that opens does, and
    /// still is.
    pub fn moves_on(&self, now: Instant) -> bool {
        match (self.began, self.last()) {
            (Some(began), Some(last)) => last - began >= TRANSITION && now - last < LONGEST && self.changes.len() >= RHYTHM,
            _ => false,
        }
    }

    /// In motion for only a short while: likely a transition that will end,
    /// worth waiting for so that it is reported with what else changed.
    pub fn is_transition(&self) -> bool {
        match (self.began, self.last()) {
            (Some(began), Some(last)) => last - began < TRANSITION,
            _ => false,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_pause_is_remembered_at_the_rate_frames_come() {
        let start = Instant::now();
        let mut tile = Activity::new(Duration::from_secs(2));
        // It moves for a second and then rests for one, over and over.
        for rate in [30, 60] {
            let mut last = start;
            for n in 0..3 * rate {
                let at = Duration::from_secs(u64::from(2 * (n / rate))) + Duration::from_secs(1) * (n % rate) / rate;
                last = start + at;
                tile.changed(last, (u64::from(n), u64::from(n + 1)), 3000, Duration::from_millis(60), Duration::from_secs(2));
            }
            let quiet = tile.settles().unwrap() - last;
            assert!(quiet > Duration::from_secs(1), "{rate}: {quiet:?}");
            tile = Activity::new(Duration::from_secs(2));
        }
    }
}
