//! The Fn (Globe) key held alone is push to talk. Which keys AppKit tells of
//! goes in, what voice does comes out. Fn is also half of ordinary chords
//! (Fn with an arrow, ⌫ or F5), which must never talk.

use std::time::{Duration, Instant};

/// How long Fn is held alone before voice starts.
pub(super) const WAIT: Duration = Duration::from_millis(250);
/// How often it is looked whether Fn is still down while it talks: AppKit
/// does not tell of a key let go while a menu of macOS is open, and the
/// microphone must not stay on.
const CHECK: Duration = Duration::from_millis(200);
/// AppKit's code of the Fn key.
const FN: u16 = 63;
/// A press macOS can make of the Globe key itself, for its own action on it.
const GLOBE: u16 = 179;
/// Of `NSEvent.modifierFlags`. The arrows and F-keys have `FN_FLAG` too.
const FN_FLAG: usize = 1 << 23;
/// Shift, Control, Option and Command.
const OTHERS: usize = 0b1111 << 17;

/// What a key event is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Down,
    Up,
    /// A modifier went down or up.
    Flags,
}

/// What the Fn key does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FnKey {
    /// It went down with no other key.
    Down,
    Up,
    /// Another key went down with it.
    Chord,
}

/// Looks at every key NyX gets, and tells of those that matter to Fn.
///
/// It does not remember which other keys are down: a key let go while
/// another app or a system panel had the keys is never told of, and Fn would
/// stay deaf until that key was pressed again. A key that is held repeats, so
/// it makes a chord right after Fn goes down anyway.
#[derive(Clone, Copy, Debug, Default)]
pub struct Watch {
    down: bool,
    /// Fn went down while another modifier was: it counts from when that one
    /// is let go, unless a key comes first.
    pending: bool,
    /// Another key went down with it: it is no hold any more.
    chord: bool,
}

/// Whether Fn, and whether another modifier, is down.
pub fn split(flags: usize) -> (bool, bool) {
    (flags & FN_FLAG != 0, flags & OTHERS != 0)
}

impl Watch {
    pub fn key(&mut self, kind: Kind, code: u16, flags: usize) -> Option<FnKey> {
        if code == GLOBE {
            return None;
        }
        let (fn_down, others) = split(flags);
        if kind == Kind::Flags && code == FN && fn_down {
            return self.went_down(others);
        }
        if !self.down {
            return None;
        }
        // Also when it was let go while another app had the keys.
        if !fn_down {
            *self = Watch::default();
            return Some(FnKey::Up);
        }
        match kind {
            Kind::Down => self.pending = false,
            Kind::Flags if others => {}
            Kind::Flags if std::mem::take(&mut self.pending) => {
                self.chord = false;
                return Some(FnKey::Down);
            }
            _ => return None,
        }
        self.chord = true;
        Some(FnKey::Chord)
    }

    /// NyX gets the keys while the modifiers are `flags`: Fn may have gone
    /// down before. That it is up is for the events to say.
    pub fn look(&mut self, flags: usize) -> Option<FnKey> {
        let (fn_down, others) = split(flags);
        if !fn_down {
            self.chord = false;
            return None;
        }
        // The chord may be what moved the keys.
        if self.down && self.chord { None } else { self.went_down(others) }
    }

    /// Another key went down that AppKit does not tell of.
    pub fn other_key(&mut self) -> Option<FnKey> {
        self.pending = false;
        self.chord = self.down;
        self.down.then_some(FnKey::Chord)
    }

    fn went_down(&mut self, others: bool) -> Option<FnKey> {
        *self = Watch { down: true, pending: others, chord: false };
        (!others).then_some(FnKey::Down)
    }
}

/// What voice does about it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Talk {
    /// The words are done.
    Finish,
    /// It was a chord after all: nothing was meant to be said.
    Discard,
    /// There was nothing to talk to.
    Nowhere,
}

/// Whether Fn is held to talk.
#[derive(Clone, Copy, Debug, Default)]
pub struct Hold {
    state: State,
    /// macOS has said of itself that Fn is down, since it went down.
    shown: bool,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum State {
    #[default]
    No,
    /// Down alone; it talks from this moment on.
    Waiting(Instant),
    Talking,
    /// The same, but nothing would take the words.
    Nowhere,
}

impl Hold {
    pub fn key(&mut self, key: FnKey, now: Instant) -> Option<Talk> {
        let was = std::mem::take(self).state;
        match key {
            FnKey::Down => {
                self.state = State::Waiting(now + WAIT);
                // Still talking: it was let go where NyX is not told of
                // keys, as while a menu of macOS is open.
                (was == State::Talking).then_some(Talk::Finish)
            }
            FnKey::Up if was == State::Nowhere => Some(Talk::Nowhere),
            FnKey::Up => (was == State::Talking).then_some(Talk::Finish),
            FnKey::Chord => (was == State::Talking).then_some(Talk::Discard),
        }
    }

    /// Nothing takes words now. That is said only as Fn is let go: until
    /// then it can become a chord, which has nothing to do with voice.
    pub fn nowhere(&mut self) {
        self.state = State::Nowhere;
    }

    /// The window lost the keys, which counts as letting go; but then there
    /// is nothing to say to the person.
    pub fn left(&mut self, now: Instant) -> Option<Talk> {
        self.key(FnKey::Up, now).filter(|talk| *talk != Talk::Nowhere)
    }

    pub fn is_up(&self) -> bool {
        self.state == State::No
    }

    /// Whether Fn was let go without an event, as macOS says that it is
    /// `down` or not. That counts only once it has said "down" in this hold:
    /// a program that remaps keys can keep Fn out of what macOS says.
    pub fn lost(&mut self, down: bool) -> bool {
        self.shown |= down;
        self.shown && !down
    }

    /// Whether voice starts now, and when to ask again: never while Fn is
    /// up. Without a window that is `ready` it goes on waiting, for one to
    /// get the keys.
    pub fn due(&mut self, now: Instant, ready: bool) -> (bool, Option<Instant>) {
        match self.state {
            State::No => (false, None),
            State::Waiting(at) if at > now => (false, Some(at)),
            State::Waiting(_) if !ready => (false, None),
            State::Waiting(_) => {
                self.state = State::Talking;
                (true, Some(now + CHECK))
            }
            State::Talking | State::Nowhere => (false, Some(now + CHECK)),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const LEFT: u16 = 123;
    const COMMAND: usize = 1 << 20;

    fn ms(n: u64) -> Duration {
        Duration::from_millis(n)
    }

    #[test]
    fn fn_alone_goes_down_and_up() {
        let mut w = Watch::default();
        assert_eq!(w.key(Kind::Flags, FN, FN_FLAG), Some(FnKey::Down));
        // What macOS makes of the Globe key is no other key.
        assert_eq!(w.key(Kind::Down, GLOBE, FN_FLAG), None);
        assert_eq!(w.key(Kind::Flags, FN, 0), Some(FnKey::Up));
        assert_eq!(w.key(Kind::Down, 0, 0), None, "typing is nothing to it");
        assert_eq!(w.key(Kind::Up, 0, 0), None);
    }

    #[test]
    fn another_key_makes_a_chord() {
        let mut w = Watch::default();
        w.key(Kind::Flags, FN, FN_FLAG);
        assert_eq!(w.key(Kind::Down, LEFT, FN_FLAG), Some(FnKey::Chord));
        w.key(Kind::Up, LEFT, FN_FLAG);
        assert_eq!(w.key(Kind::Flags, 55, FN_FLAG | COMMAND), Some(FnKey::Chord));
        w.key(Kind::Flags, 55, FN_FLAG);
        w.key(Kind::Flags, FN, 0);
        // An arrow has Fn's flag of itself.
        assert_eq!(w.key(Kind::Down, LEFT, FN_FLAG), None);
        // An arrow that is held when Fn goes down makes the chord as it
        // repeats.
        assert_eq!(w.key(Kind::Flags, FN, FN_FLAG), Some(FnKey::Down));
        assert_eq!(w.key(Kind::Down, LEFT, FN_FLAG), Some(FnKey::Chord));
        w.key(Kind::Up, LEFT, FN_FLAG);
        w.key(Kind::Flags, FN, 0);
        // ⌘ down before Fn, and a key with both.
        assert_eq!(w.key(Kind::Flags, FN, FN_FLAG | COMMAND), None);
        assert_eq!(w.key(Kind::Down, 0, FN_FLAG | COMMAND), Some(FnKey::Chord));
        assert_eq!(w.key(Kind::Flags, 55, FN_FLAG), None, "it was for that key");
        w.key(Kind::Flags, FN, 0);
        assert_eq!(w.key(Kind::Flags, FN, FN_FLAG), Some(FnKey::Down), "all are up again");
    }

    #[test]
    fn fn_counts_from_when_the_modifier_before_it_is_let_go() {
        let mut w = Watch::default();
        // As right after ⌘V.
        assert_eq!(w.key(Kind::Flags, FN, FN_FLAG | COMMAND), None);
        assert_eq!(w.key(Kind::Up, 9, FN_FLAG | COMMAND), None);
        assert_eq!(w.key(Kind::Flags, 55, FN_FLAG), Some(FnKey::Down));
        assert_eq!(w.key(Kind::Flags, FN, 0), Some(FnKey::Up));
        // Let go first, it does not count.
        w.key(Kind::Flags, FN, FN_FLAG | COMMAND);
        assert_eq!(w.key(Kind::Flags, FN, COMMAND), Some(FnKey::Up));
        assert_eq!(w.key(Kind::Flags, 55, 0), None);
    }

    #[test]
    fn fn_down_before_the_window_had_the_keys_counts() {
        let mut w = Watch::default();
        assert_eq!(w.look(0), None);
        assert_eq!(w.look(FN_FLAG), Some(FnKey::Down));
        assert_eq!(w.key(Kind::Flags, FN, 0), Some(FnKey::Up));
        // After ⌘Tab, with ⌘ still down.
        assert_eq!(w.look(FN_FLAG | COMMAND), None);
        assert_eq!(w.key(Kind::Flags, 55, FN_FLAG), Some(FnKey::Down));
        // It takes nothing away.
        assert_eq!(w.look(0), None);
        assert!(w.down);
        assert_eq!(w.key(Kind::Down, LEFT, FN_FLAG), Some(FnKey::Chord));
    }

    #[test]
    fn a_chord_that_moved_the_keys_stays_one() {
        let mut w = Watch::default();
        w.key(Kind::Flags, FN, FN_FLAG);
        w.key(Kind::Down, LEFT, FN_FLAG);
        assert_eq!(w.look(FN_FLAG), None);
        // Pressed anew it counts, also when that was in another app.
        w.key(Kind::Flags, FN, 0);
        assert_eq!(w.look(FN_FLAG), Some(FnKey::Down));
        w.key(Kind::Down, LEFT, FN_FLAG);
        w.look(0);
        assert_eq!(w.look(FN_FLAG), Some(FnKey::Down));
    }

    #[test]
    fn a_key_only_macos_told_of_makes_a_chord() {
        let mut w = Watch::default();
        assert_eq!(w.other_key(), None, "Fn is up");
        assert_eq!(w.key(Kind::Flags, FN, FN_FLAG), Some(FnKey::Down));
        assert_eq!(w.other_key(), Some(FnKey::Chord));
        assert_eq!(w.look(FN_FLAG), None, "it stays one");
        w.key(Kind::Flags, FN, 0);
        assert_eq!(w.key(Kind::Flags, FN, FN_FLAG), Some(FnKey::Down));
    }

    #[test]
    fn a_key_never_let_go_does_not_make_fn_deaf() {
        let mut w = Watch::default();
        // Its release went to another app.
        assert_eq!(w.key(Kind::Down, 36, 0), None);
        assert_eq!(w.key(Kind::Flags, FN, FN_FLAG), Some(FnKey::Down));
        assert_eq!(w.key(Kind::Flags, FN, 0), Some(FnKey::Up));
    }

    #[test]
    fn fn_let_go_in_another_app_is_noticed() {
        let mut w = Watch::default();
        w.key(Kind::Flags, FN, FN_FLAG);
        assert_eq!(w.key(Kind::Down, 0, 0), Some(FnKey::Up));
        assert_eq!(w.key(Kind::Down, 1, 0), None);
    }

    #[test]
    fn it_talks_after_the_wait_until_let_go() {
        let t0 = Instant::now();
        let mut h = Hold::default();
        assert_eq!(h.due(t0, true), (false, None), "no timer while it is up");
        assert_eq!(h.key(FnKey::Down, t0), None);
        assert_eq!(h.due(t0 + ms(100), true), (false, Some(t0 + ms(250))));
        assert_eq!(h.due(t0 + ms(250), true), (true, Some(t0 + ms(450))));
        assert_eq!(h.due(t0 + ms(300), true), (false, Some(t0 + ms(500))), "once");
        assert_eq!(h.key(FnKey::Up, t0 + ms(900)), Some(Talk::Finish));
        assert_eq!(h.key(FnKey::Up, t0 + ms(901)), None);
    }

    #[test]
    fn a_release_that_was_missed_does_not_make_fn_deaf() {
        let t0 = Instant::now();
        let mut h = Hold::default();
        h.key(FnKey::Down, t0);
        h.due(t0 + ms(250), true);
        assert_eq!(h.key(FnKey::Down, t0 + ms(5000)), Some(Talk::Finish));
        assert!(h.due(t0 + ms(5250), true).0);
    }

    #[test]
    fn macos_ends_a_hold_only_if_it_knew_of_it() {
        let t0 = Instant::now();
        let mut h = Hold::default();
        h.key(FnKey::Down, t0);
        assert!(!h.lost(false), "it may never know of Fn here");
        assert!(h.due(t0 + ms(250), true).0);
        assert!(!h.lost(false));
        assert!(!h.lost(true));
        assert!(h.lost(false));
        // Each hold anew.
        h.key(FnKey::Up, t0 + ms(400));
        h.key(FnKey::Down, t0 + ms(500));
        assert!(!h.lost(false) && !h.is_up());
    }

    #[test]
    fn nowhere_to_talk_is_told_when_fn_is_let_go_alone() {
        let t0 = Instant::now();
        let held = || {
            let mut h = Hold::default();
            h.key(FnKey::Down, t0);
            h.due(t0 + ms(250), true);
            h.nowhere();
            assert_eq!(h.due(t0 + ms(300), true), (false, Some(t0 + ms(500))));
            h
        };
        assert_eq!(held().key(FnKey::Up, t0 + ms(900)), Some(Talk::Nowhere));
        let mut h = held();
        assert_eq!(h.key(FnKey::Chord, t0 + ms(900)), None);
        assert_eq!(h.key(FnKey::Up, t0 + ms(950)), None);
        assert_eq!(held().left(t0 + ms(900)), None);
        // To leave ends what is being said all the same.
        let mut h = Hold::default();
        h.key(FnKey::Down, t0);
        h.due(t0 + ms(250), true);
        assert_eq!(h.left(t0 + ms(900)), Some(Talk::Finish));
    }

    #[test]
    fn it_waits_for_a_window_with_the_keys() {
        let t0 = Instant::now();
        let mut h = Hold::default();
        h.key(FnKey::Down, t0);
        assert_eq!(h.due(t0 + ms(300), false), (false, None), "no timer until then");
        assert!(h.due(t0 + ms(900), true).0);
    }

    #[test]
    fn a_tap_or_a_chord_does_not_talk() {
        let t0 = Instant::now();
        for key in [FnKey::Up, FnKey::Chord] {
            let mut h = Hold::default();
            h.key(FnKey::Down, t0);
            assert_eq!(h.key(key, t0 + ms(100)), None);
            assert_eq!(h.due(t0 + ms(300), true), (false, None), "{key:?}");
        }
        // A key that comes later takes back what was begun.
        let mut h = Hold::default();
        h.key(FnKey::Down, t0);
        h.due(t0 + ms(250), true);
        assert_eq!(h.key(FnKey::Chord, t0 + ms(400)), Some(Talk::Discard));
        assert_eq!(h.key(FnKey::Up, t0 + ms(500)), None);
    }
}
