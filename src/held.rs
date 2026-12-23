//! A key held down after what took it has closed: ↩ on an item of a menu, Esc
//! in the finder. What repeats is not for what has the keys next. Plain
//! state, so it can be tested without a window.

/// What the keys go to first, of what NyX draws over the panes; `Below` is
/// all the rest: the pane, and the panels beside it.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Taker {
    Rename,
    Popup,
    SidebarMenu,
    SidebarField,
    Finder,
    History,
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
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_repeats_does_not_reach_what_is_under_a_menu() {
        let mut held = Held::default();
        for over in [Taker::Rename, Taker::Popup, Taker::SidebarMenu, Taker::SidebarField, Taker::Finder, Taker::History] {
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
}
