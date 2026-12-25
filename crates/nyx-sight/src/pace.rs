//! When frames are acknowledged, which is what the browser waits for before it
//! sends more: holding that back sets the pace.

use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Times from one frame to the next, taken by turns. Two of different length
/// see through what moves in step with one: it would seem to stand still.
pub type Gaps = [Duration; 2];

pub(crate) struct Pace {
    gaps: Gaps,
    turn: usize,
    /// The screencast the frames are of.
    session: Option<u64>,
    /// When the frame that came last is acknowledged.
    beat: Instant,
    /// The frames to acknowledge, by their screencast, and when.
    waiting: VecDeque<(u64, Instant)>,
}

impl Pace {
    pub fn new(gaps: Gaps, now: Instant) -> Pace {
        Pace { gaps, turn: 0, session: None, beat: now, waiting: VecDeque::new() }
    }

    /// Goes on at another pace. At a quicker one nothing is held back any more
    /// for the one before: all that waits is due.
    pub fn set(&mut self, gaps: Gaps, now: Instant) {
        if gaps.iter().sum::<Duration>() < self.gaps.iter().sum() {
            self.beat = self.beat.min(now);
            for (_, at) in &mut self.waiting {
                *at = (*at).min(now);
            }
        }
        self.gaps = gaps;
    }

    /// A frame of this screencast came. Counted from when the last one was due,
    /// not from when this one came, or the time the browser takes would slow the
    /// pace down.
    pub fn came(&mut self, session: u64, received: Instant) {
        if self.session.replace(session) != Some(session) {
            // The browser counts those of the one before no more, and is not to
            // wait for them.
            self.waiting.clear();
            self.beat = self.beat.min(received);
        }
        self.beat = (self.beat + self.gaps[self.turn]).max(received);
        self.turn ^= 1;
        self.waiting.push_back((session, self.beat));
    }

    /// When the next one is due.
    pub fn next(&self) -> Option<Instant> {
        self.waiting.front().map(|(_, at)| *at)
    }

    /// One to acknowledge `now`.
    pub fn due(&mut self, now: Instant) -> Option<u64> {
        self.waiting.pop_front_if(|(_, at)| *at <= now).map(|(session, _)| session)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const QUICK: Gaps = [Duration::from_millis(16); 2];
    const SLOW: Gaps = [Duration::from_millis(105), Duration::from_millis(135)];

    /// A page drawn anew every 10 ms until `until`, and a browser that sends as
    /// many frames ahead as it may, and the last it held back once it may
    /// again: when each was sent, and which drawing it is of.
    struct Sim {
        pace: Pace,
        start: Instant,
        at: u64,
        drawn: u64,
        until: u64,
        sent: Vec<(u64, u64)>,
        session: u64,
        flying: u32,
    }

    impl Sim {
        fn new(gaps: Gaps) -> Sim {
            let start = Instant::now();
            Sim { pace: Pace::new(gaps, start), start, at: 0, drawn: 0, until: u64::MAX, sent: vec![], session: 1, flying: 0 }
        }

        fn now(&self) -> Instant {
            self.start + Duration::from_millis(self.at)
        }

        fn acknowledged(&mut self) {
            while let Some(session) = self.pace.due(self.now()) {
                self.flying -= u32::from(session == self.session);
            }
        }

        fn run(&mut self, time: u64) {
            for _ in 0..time {
                if self.at.is_multiple_of(10) && self.at <= self.until {
                    self.drawn = self.at;
                }
                self.acknowledged();
                if self.flying < 3 && self.sent.last().is_none_or(|(_, of)| *of < self.drawn) {
                    self.flying += 1;
                    self.sent.push((self.at, self.drawn));
                    self.pace.came(self.session, self.now());
                }
                self.at += 1;
            }
        }

        fn since(&self, at: u64) -> usize {
            self.sent.iter().filter(|(sent, _)| *sent >= at).count()
        }
    }

    #[test]
    fn a_slow_pace_sends_what_is_there_now_and_always_the_last() {
        for until in (2000..2300).step_by(10) {
            let mut sim = Sim::new(SLOW);
            sim.until = until;
            sim.run(3000);
            // Eight or so a second, but for those that go ahead.
            assert!((16..=24).contains(&sim.sent.len()), "{}", sim.sent.len());
            // None was drawn long before it was sent.
            assert!(sim.sent.iter().all(|(sent, of)| sent - of < 10 || *of == until), "{:?}", sim.sent);
            let (sent, of) = *sim.sent.last().unwrap();
            assert_eq!(of, until);
            assert!(sent - of <= 135, "{sent} for {of}");
            // One change after a rest is sent at once.
            (sim.until, sim.drawn) = (sim.at, sim.at);
            let changed = sim.at;
            sim.run(5);
            assert_eq!(sim.sent.last().unwrap().1, changed - changed % 10);
        }
    }

    #[test]
    fn another_screencast_is_not_held_back_by_the_one_before() {
        for from in 1000..1120 {
            let mut sim = Sim::new(SLOW);
            sim.run(from);
            // It begins with a frame of what is there.
            (sim.session, sim.flying) = (2, 1);
            sim.pace.came(2, sim.now());
            assert!(sim.pace.next().unwrap() <= sim.now() + SLOW[1]);
            sim.until = from + 90;
            sim.run(300);
            let (sent, of) = *sim.sent.last().unwrap();
            assert!(of == (from + 90) / 10 * 10 && sent - of <= 135, "{sent} for {of}");
        }
    }

    #[test]
    fn the_pace_is_not_even_where_it_is_slow() {
        let mut sim = Sim::new(SLOW);
        sim.run(2000);
        let times: Vec<u64> = sim.sent.windows(2).skip(4).map(|w| w[1].0 - w[0].0).collect();
        assert!(times.windows(2).all(|w| w[0].abs_diff(w[1]) >= 20 && w[0] + w[1] == 240), "{times:?}");
    }

    #[test]
    fn a_quicker_pace_begins_at_once_and_a_slower_one_when_what_waits_is_through() {
        for from in 1000..1120 {
            let mut sim = Sim::new(SLOW);
            sim.run(from);
            sim.pace.set(QUICK, sim.now());
            assert!(sim.pace.next().is_none_or(|at| at <= sim.now()));
            sim.run(320);
            assert!((18..=24).contains(&sim.since(from)), "{} from {from}", sim.since(from));
            let from = sim.at;
            sim.pace.set(SLOW, sim.now());
            sim.run(960);
            assert!((7..=12).contains(&sim.since(from)), "{} from {from}", sim.since(from));
        }
    }
}
