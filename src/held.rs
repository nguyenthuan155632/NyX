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
    /// The glass controls, which take only Esc.
    Glass,
    Git,
    Tree,
    Find,
    #[default]
    Below,
}

/// What took the key pressed last.
#[derive(Clone, Copy, Debug, Default)]
pub struct Held(Taker);

impl Held {
    /// A key came while `now` has them, `repeat`ed or pressed anew, with ⌘
    /// or not; whether it counts. Shortcuts go on past what they closed:
    /// they say themselves whether they repeat.
    pub fn key(&mut self, repeat: bool, command: bool, now: Taker) -> bool {
        if !repeat {
            self.0 = now;
        }
        command || self.0 == now
    }

    /// Text came from an input method while `now` has the keys: a key was
    /// pressed that it kept to itself. Held down, the same key comes as one
    /// that repeats once nothing is composed any more. `text` is empty when a
    /// composition ends, which no key needs to do.
    pub fn composed(&mut self, text: &str, now: Taker) {
        if !text.is_empty() {
            self.0 = now;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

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
            Taker::Glass,
            Taker::Git,
            Taker::Tree,
            Taker::Find,
        ] {
            assert!(held.key(false, false, over));
            assert!(held.key(true, false, over), "it is still open: an arrow repeats");
            // It closed, and the key is still down.
            for _ in 0..3 {
                assert!(!held.key(true, false, Taker::Below), "{over:?}");
            }
            assert!(held.key(true, true, Taker::Below), "a shortcut goes on");
            assert!(held.key(false, false, Taker::Below), "pressed anew");
            assert!(held.key(true, false, Taker::Below));
        }
        // Nor what one opens over another.
        held.key(false, false, Taker::Popup);
        assert!(!held.key(true, false, Taker::Finder));
        // One that opens under a held key does not get it: it was the pane's.
        held.key(false, false, Taker::Below);
        assert!(!held.key(true, false, Taker::Popup));
    }

    #[test]
    fn a_key_the_input_method_kept_to_itself_counts_as_pressed() {
        let mut held = Held::default();
        // ⌘P in the terminal, a word in Telex, then ⌫ held down: its first
        // presses change what is composed, and the rest come as repeats.
        assert!(held.key(false, true, Taker::Below));
        held.composed("vie", Taker::Finder);
        held.composed("viê", Taker::Finder);
        held.composed("", Taker::Finder);
        assert!(held.key(true, false, Taker::Finder));
        // ↩ closes it; what repeats of that is still for nobody, also when
        // the composition is told to have ended.
        held.key(false, false, Taker::Finder);
        held.composed("", Taker::Below);
        assert!(!held.key(true, false, Taker::Below));
        // A word in the terminal, and ⌫ held down there.
        held.composed("ba", Taker::Below);
        assert!(held.key(true, false, Taker::Below));
    }
}
