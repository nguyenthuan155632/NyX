//! When the tip of a button shows: once the pointer has rested on it for a
//! moment, until it leaves, a button is pressed or a key is. Plain state, so
//! it can be tested without a window; `ui::menu` draws the tip.

use std::time::{Duration, Instant};

use crate::ui::Hit;

/// How long the pointer rests before the tip shows.
pub const REST: Duration = Duration::from_millis(500);

#[derive(Clone, Copy, Debug, Default)]
pub struct Tips {
    /// The button under the pointer.
    on: Option<Hit>,
    state: State,
}

#[derive(Clone, Copy, Debug, Default, PartialEq)]
enum State {
    /// Nothing until the pointer goes to another button.
    #[default]
    Done,
    Due(Instant),
    Shown,
}

impl Tips {
    /// The pointer moved, and is on the button `on` or on none. Whether the
    /// tip that showed is to go.
    pub fn over(&mut self, on: Option<Hit>, now: Instant) -> bool {
        if self.on == on {
            // It has to rest.
            if let State::Due(at) = &mut self.state {
                *at = now + REST;
            }
            return false;
        }
        self.on = on;
        let next = if on.is_some() { State::Due(now + REST) } else { State::Done };
        std::mem::replace(&mut self.state, next) == State::Shown
    }

    /// A press, a key, a scroll: none on this button any more. Whether one
    /// showed.
    pub fn put_away(&mut self) -> bool {
        std::mem::take(&mut self.state) == State::Shown
    }

    /// Shows the tip that is due. Whether it did, and else when to ask again.
    pub fn poll(&mut self, now: Instant) -> (bool, Option<Instant>) {
        match self.state {
            State::Due(at) if at <= now => {
                self.state = State::Shown;
                (true, None)
            }
            State::Due(at) => (false, Some(at)),
            _ => (false, None),
        }
    }

    pub fn shown(&self) -> Option<Hit> {
        self.on.filter(|_| self.state == State::Shown)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_tip_shows_after_a_rest_and_goes_on_leaving() {
        let (mut tips, t0) = (Tips::default(), Instant::now());
        let ms = |n| t0 + Duration::from_millis(n);
        assert!(!tips.over(Some(Hit::GitButton), t0));
        assert_eq!(tips.poll(ms(100)), (false, Some(t0 + REST)));
        // Still moving: it waits anew.
        assert!(!tips.over(Some(Hit::GitButton), ms(300)));
        assert_eq!(tips.poll(ms(600)), (false, Some(ms(800))));
        assert_eq!(tips.shown(), None);
        assert_eq!(tips.poll(ms(800)), (true, None));
        assert_eq!(tips.shown(), Some(Hit::GitButton));
        // Shown it stays, and asks for nothing more.
        assert!(!tips.over(Some(Hit::GitButton), ms(900)));
        assert_eq!(tips.poll(ms(5000)), (false, None));
        assert!(tips.over(None, ms(5001)));
        assert_eq!((tips.shown(), tips.poll(ms(9000))), (None, (false, None)));
    }

    #[test]
    fn a_press_or_a_key_puts_it_away_until_the_pointer_comes_back() {
        let (mut tips, t0) = (Tips::default(), Instant::now());
        tips.over(Some(Hit::GitButton), t0);
        assert!(!tips.put_away(), "none showed yet");
        assert_eq!(tips.poll(t0 + 2 * REST), (false, None));
        tips.over(Some(Hit::GitButton), t0 + 2 * REST);
        assert_eq!(tips.poll(t0 + 9 * REST), (false, None), "still on the button pressed");
        // Another button is another tip.
        tips.over(Some(Hit::WebButton), t0 + 9 * REST);
        assert_eq!(tips.poll(t0 + 10 * REST), (true, None));
        assert!(tips.put_away());
        assert_eq!(tips.shown(), None);
    }
}
