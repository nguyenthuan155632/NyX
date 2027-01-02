//! How much of everything there is: sizes of what comes in, turns, rounds,
//! wake-ups and the budget of a Council.

use serde::{Deserialize, Serialize};

use crate::ids::{BranchId, Millis, SeatId, Seq, none};

pub const MAX_SEATS: usize = 5;
pub const MIN_SEATS: usize = 2;

/// Most bytes of one message, evidence aside. Looked at before it is read.
pub const MAX_MESSAGE: usize = 64 * 1024;
/// Most bytes of a piece of evidence.
pub const MAX_EVIDENCE: usize = 1024 * 1024;
pub const MAX_TURN: usize = 1200;
pub const MAX_CLAIM: usize = 280;
pub const MAX_CLAIMS: usize = 30;
/// A reason, a concern, a name of a branch.
pub const MAX_SHORT: usize = 600;
pub const MAX_TITLE: usize = 120;
/// What is signed is never cut, so it has to fit a page.
pub const MAX_WORDING: usize = 3000;
/// A private note, or an answer to a sealed question.
pub const MAX_NOTE: usize = 4000;
pub const MAX_LIST: usize = 40;
/// Longest path that is taken, and that a notice may name.
pub const MAX_PATH: usize = 120;
/// First lines of evidence that are kept in the state.
pub const MAX_HEAD: usize = 4000;

/// Turns in a row that bring nothing, before a topic stops.
pub const NOTHING_NEW: u32 = 2;
/// Turns of agents in the open talk after the last word of the person.
pub const TALK_RESTS: u32 = 6;
/// Words in a row that are a quote of a private note.
pub const QUOTE: usize = 8;

pub const MAX_BRANCHES: usize = 4;
pub const MAX_DEPTH: usize = 3;
/// Branches with agents at work at the same time.
pub const MAX_AT_WORK: usize = 2;

pub const INVITATION: Millis = 10 * 60_000;
pub const HOUR: Millis = 60 * 60_000;
pub const DAY: Millis = 24 * HOUR;
/// How long a queued bell may take to begin a turn of Codex before the person
/// is asked to send it. Without its background server it takes up to ten
/// seconds.
pub const QUEUE_WAIT: Millis = 20_000;
/// Wake-ups of one seat in an hour.
pub const WAKES_AN_HOUR: usize = 6;
/// What the start offers for the whole Council.
pub const WAKES: u32 = 20;

/// What the person allows. Never raised by an agent.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct Budget {
    /// Of one agent in one topic.
    pub turns: u32,
    /// Of envelopes about one decision.
    pub rounds: u32,
    /// Of work; pauses are not counted.
    pub minutes: u32,
    /// At the same time.
    pub experiments: u32,
    /// Minutes until an answer that is due is asked for again, and until it
    /// counts as no answer.
    pub remind: u32,
    pub give_up: u32,
    /// For what is known of the cost. None: no limit.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub cents: Option<u32>,
}

impl Default for Budget {
    fn default() -> Self {
        Self {
            turns: 4,
            rounds: 3,
            minutes: 90,
            experiments: 2,
            remind: 10,
            give_up: 20,
            cents: None,
        }
    }
}

/// Who may talk when.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Policy {
    Manual,
    #[default]
    Checkpoints,
    Adaptive,
    Autonomous,
}

impl Policy {
    /// If agents may begin a topic, and settle a contract inside the scope.
    pub fn is_free(self) -> bool {
        matches!(self, Self::Adaptive | Self::Autonomous)
    }
}

/// One wake-up that was used.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Rung {
    pub seat: SeatId,
    pub branch: BranchId,
    pub why: RingWhy,
    pub at: Seq,
    pub time: Millis,
}

/// News that only has to be read wakes nobody.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum RingWhy {
    #[default]
    Due,
    /// The person said something.
    Word,
    Phase,
    Invitation,
}

/// Consent to wake, its limit and what was used: of the whole Council, over
/// all its branches.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Wakes {
    #[serde(default)]
    pub allowed: bool,
    #[serde(default)]
    pub limit: u32,
    /// For whom. Empty: for all.
    #[serde(default, skip_serializing_if = "none")]
    pub seats: Vec<SeatId>,
    /// Took a seat since the person was asked, so it is not meant yet.
    #[serde(default, skip_serializing_if = "none")]
    pub new: Vec<SeatId>,
    #[serde(default, skip_serializing_if = "none")]
    pub used: Vec<Rung>,
}

/// Why nobody is woken.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum NoWake {
    NoConsent,
    Limit,
    AnHour(SeatId),
}

impl Wakes {
    pub fn is_for(&self, seat: SeatId) -> bool {
        self.allowed
            && !self.new.contains(&seat)
            && (self.seats.is_empty() || self.seats.contains(&seat))
    }

    pub fn left(&self) -> u32 {
        if self.allowed { self.limit.saturating_sub(self.used.len() as u32) } else { 0 }
    }

    /// If all of `seats` may be woken at `at`: all of them, or none.
    pub fn may(&self, seats: &[SeatId], at: Millis) -> Result<(), NoWake> {
        if seats.is_empty() || !seats.iter().all(|s| self.is_for(*s)) {
            return Err(NoWake::NoConsent);
        }
        if (self.left() as usize) < seats.len() {
            return Err(NoWake::Limit);
        }
        for seat in seats {
            let now = self
                .used
                .iter()
                .filter(|r| r.seat == *seat && r.time.saturating_add(HOUR) > at)
                .count();
            let asked = seats.iter().filter(|s| *s == seat).count();
            if now + asked > WAKES_AN_HOUR {
                return Err(NoWake::AnHour(*seat));
            }
        }
        Ok(())
    }
}

/// How long it worked, pauses not counted.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Worked {
    /// None while it is paused.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub since: Option<Millis>,
    #[serde(default)]
    pub before: Millis,
}

impl Worked {
    pub fn until(&self, at: Millis) -> Millis {
        self.before.saturating_add(self.since.map_or(0, |since| at.saturating_sub(since)))
    }

    pub(crate) fn stop(&mut self, at: Millis) {
        self.before = self.until(at);
        self.since = None;
    }

    pub(crate) fn go_on(&mut self, at: Millis) {
        self.since.get_or_insert(at);
    }
}

/// What NyX knows of things that it does not count itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Known {
    /// Of those whose client tells it. Never added up with what is not known.
    pub cents: Option<u32>,
    /// The limit of a subscription is used up, as last heard. It may stop a
    /// wake-up, and never allows one.
    pub used_up: bool,
}

/// How much of the time is used, in percent.
pub fn percent(worked: Millis, minutes: u32) -> u32 {
    if minutes == 0 {
        return 0;
    }
    (worked / 600 / u64::from(minutes)).min(1000) as u32
}

/// What a page or a brief says of the budget.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize)]
pub struct Left {
    pub minutes_used: u64,
    pub minutes: u32,
    pub turns_each: u32,
    pub rounds: u32,
    pub wakes_left: u32,
    /// At 80 % what is open should be finished; at 100 % nothing new begins.
    #[serde(skip_serializing_if = "none")]
    pub finish: bool,
    #[serde(skip_serializing_if = "none")]
    pub used_up: bool,
}

#[cfg(test)]
mod tests {
    use super::*;

    fn rung(seat: SeatId, time: Millis) -> Rung {
        Rung { seat, branch: BranchId::main(), why: RingWhy::Due, at: 1, time }
    }

    #[test]
    fn six_an_hour_for_each_seat() {
        let mut wakes = Wakes { allowed: true, limit: 20, ..Wakes::default() };
        for n in 0..6 {
            assert_eq!(wakes.may(&[SeatId::A], n * 60_000), Ok(()));
            wakes.used.push(rung(SeatId::A, n * 60_000));
        }
        let at = 7 * 60_000;
        assert_eq!(wakes.may(&[SeatId::A], at), Err(NoWake::AnHour(SeatId::A)));
        assert_eq!(wakes.may(&[SeatId::B], at), Ok(()));
        assert_eq!(wakes.may(&[SeatId::A, SeatId::B], at), Err(NoWake::AnHour(SeatId::A)));
        assert_eq!(wakes.may(&[SeatId::A], HOUR + 1), Ok(()));
    }

    #[test]
    fn consent_is_for_who_was_named() {
        let mut wakes = Wakes { allowed: true, limit: 9, ..Wakes::default() };
        wakes.seats = vec![SeatId::A];
        assert_eq!(wakes.may(&[SeatId::B], 0), Err(NoWake::NoConsent));
        wakes.seats.clear();
        wakes.new = vec![SeatId::B];
        assert_eq!(wakes.may(&[SeatId::B], 0), Err(NoWake::NoConsent));
        wakes.allowed = false;
        assert_eq!(wakes.may(&[SeatId::A], 0), Err(NoWake::NoConsent));
    }

    #[test]
    fn a_pause_is_not_work() {
        let mut worked = Worked { since: Some(1000), before: 0 };
        worked.stop(4000);
        assert_eq!(worked.until(90_000), 3000);
        worked.go_on(100_000);
        assert_eq!(worked.until(101_000), 4000);
        // A clock that was set back counts nothing, and takes nothing away.
        assert_eq!(worked.until(50), 3000);
        assert_eq!(percent(45 * 60_000, 90), 50);
    }
}
