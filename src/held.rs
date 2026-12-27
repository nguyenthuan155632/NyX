//! A key held down after what took it has closed: ↩ on an item of a menu, Esc
//! in the finder. What repeats is not for what has the keys next. Plain
//! state, so it can be tested without a window.

/// What the keys go to first, of what NyX draws over the panes and beside
/// them; `Below` is the pane itself.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Taker {
    Rename,
    Popup,
    SidebarMenu,
    SidebarField,
    Finder,
    History,
    /// The list of browser workers.
    Workers,
    Phone,
    /// The glass controls, which take only Esc.
    Glass,
    /// The instruction of Pilot.
    Pilot,
    Git,
    Tree,
    Find,
    #[default]
    Below,
}

/// A key that came.
#[derive(Clone, Copy, Debug)]
pub struct Stroke {
    /// It is Return, or Enter.
    pub enter: bool,
    /// It is held down, not pressed anew.
    pub repeat: bool,
    /// With ⌘.
    pub command: bool,
}

/// What took the key pressed last.
#[derive(Clone, Copy, Debug, Default)]
pub struct Held {
    taker: Taker,
    /// It is a Return that Pilot took, which can put a draft in a prompt.
    pilots: bool,
}

impl Held {
    /// A key came while `now` has them; whether it counts. Shortcuts go on
    /// past what they closed: they say themselves whether they repeat. ⌘↩ is
    /// none when Pilot took it: with ⌘ or without, it is Pilot's until it is let
    /// go, whichever window or pane has the keys by then. A page sees to that
    /// itself: it gets no key that was down before it had them.
    pub fn key(&mut self, stroke: Stroke, now: Taker) -> bool {
        if !stroke.repeat {
            (self.taker, self.pilots) = (now, stroke.enter && now == Taker::Pilot);
        }
        stroke.command && !self.pilots || self.taker == now
    }

    /// The Return that was just pressed is Pilot's, though it has not the keys
    /// any more.
    pub fn is_pilots(&mut self) {
        (self.taker, self.pilots) = (Taker::Pilot, true);
    }

    /// Text came from an input method while `now` has the keys: a key was
    /// pressed that it kept to itself. Held down, the same key comes as one
    /// that repeats once nothing is composed any more. `text` is empty when a
    /// composition ends, which no key needs to do.
    pub fn composed(&mut self, text: &str, now: Taker) {
        if !text.is_empty() {
            (self.taker, self.pilots) = (now, false);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    impl Held {
        /// A key that is not Return.
        fn other(&mut self, repeat: bool, command: bool, now: Taker) -> bool {
            self.key(Stroke { enter: false, repeat, command }, now)
        }

        fn enter(&mut self, repeat: bool, command: bool, now: Taker) -> bool {
            self.key(Stroke { enter: true, repeat, command }, now)
        }
    }

    /// Pressed with ⌘ or not, and held with ⌘ or not.
    #[test]
    fn a_return_that_pilot_took_is_nobody_elses_until_it_is_pressed_anew() {
        for (pressed, repeats) in [(true, true), (true, false), (false, false), (false, true)] {
            let mut held = Held::default();
            assert!(held.enter(false, pressed, Taker::Pilot));
            assert!(held.enter(true, repeats, Taker::Pilot), "it still has the keys, and says itself what repeats");
            // The pane with the focus for a minute, then fields, also of
            // another window.
            for now in std::iter::repeat_n(Taker::Below, 600).chain([Taker::Finder, Taker::Git, Taker::Below]) {
                assert!(!held.enter(true, repeats, now), "{now:?}");
            }
            // The next one is the pane's, however long it is held.
            for repeat in [false, true, true] {
                assert!(held.enter(repeat, true, Taker::Below));
            }
        }
    }

    #[test]
    fn a_return_that_came_too_late_for_pilot_is_not_the_panes_either() {
        for command in [true, false] {
            let mut held = Held::default();
            assert!(held.enter(false, command, Taker::Below));
            held.is_pilots();
            assert!(!held.enter(true, command, Taker::Below));
            // Another key is no part of it, nor is one that was composed.
            assert!(held.other(false, true, Taker::Below) && held.other(true, true, Taker::Below));
            held.is_pilots();
            held.composed("ệ", Taker::Below);
            assert!(held.other(true, command, Taker::Below));
        }
        // Of other keys that Pilot took ⌘ goes on, as before.
        let mut held = Held::default();
        assert!(held.other(false, true, Taker::Pilot) && held.other(true, true, Taker::Below));
    }

    #[test]
    fn what_repeats_does_not_reach_what_is_under_a_menu() {
        let mut held = Held::default();
        for over in [
            Taker::Rename,
            Taker::Popup,
            Taker::SidebarMenu,
            Taker::SidebarField,
            Taker::Finder,
            Taker::History,
            Taker::Workers,
            Taker::Phone,
            Taker::Glass,
            Taker::Pilot,
            Taker::Git,
            Taker::Tree,
            Taker::Find,
        ] {
            assert!(held.other(false, false, over));
            assert!(held.other(true, false, over), "it is still open: an arrow repeats");
            // It closed, and the key is still down.
            for _ in 0..3 {
                assert!(!held.other(true, false, Taker::Below), "{over:?}");
            }
            assert!(held.other(true, true, Taker::Below), "a shortcut goes on");
            assert!(held.other(false, false, Taker::Below), "pressed anew");
            assert!(held.other(true, false, Taker::Below));
        }
        // Nor what one opens over another.
        held.other(false, false, Taker::Popup);
        assert!(!held.other(true, false, Taker::Finder));
        // One that opens under a held key does not get it: it was the pane's.
        held.other(false, false, Taker::Below);
        assert!(!held.other(true, false, Taker::Popup));
    }

    #[test]
    fn a_key_the_input_method_kept_to_itself_counts_as_pressed() {
        let mut held = Held::default();
        // ⌘P in the terminal, a word in Telex, then ⌫ held down: its first
        // presses change what is composed, and the rest come as repeats.
        assert!(held.other(false, true, Taker::Below));
        held.composed("vie", Taker::Finder);
        held.composed("viê", Taker::Finder);
        held.composed("", Taker::Finder);
        assert!(held.other(true, false, Taker::Finder));
        // ↩ closes it; what repeats of that is still for nobody, also when
        // the composition is told to have ended.
        held.other(false, false, Taker::Finder);
        held.composed("", Taker::Below);
        assert!(!held.other(true, false, Taker::Below));
        // A word in the terminal, and ⌫ held down there.
        held.composed("ba", Taker::Below);
        assert!(held.other(true, false, Taker::Below));
    }
}
