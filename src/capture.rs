//! Which pane the mouse belongs to while buttons are held. Plain state, so it
//! can be tested without a window.

/// A set of mouse buttons, by protocol code (see `app::pointer::button_code`).
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(crate) struct Buttons(u8);

impl Buttons {
    pub(crate) fn insert(&mut self, code: u8) {
        self.0 |= 1 << code;
    }

    /// Removes `code`; whether it was in the set.
    pub(crate) fn remove(&mut self, code: u8) -> bool {
        let had = self.contains(code);
        self.0 &= !(1 << code);
        had
    }

    fn contains(self, code: u8) -> bool {
        self.0 & (1 << code) != 0
    }

    pub(crate) fn is_empty(self) -> bool {
        self.0 == 0
    }

    /// The lowest code in the set: the button a drag report names.
    pub(crate) fn first(self) -> Option<u8> {
        (self.0 != 0).then(|| self.0.trailing_zeros() as u8)
    }
}

/// The pane that gets the motion and releases of the buttons pressed over
/// it, until all of them are released, even when the pointer leaves it.
/// A press the chrome took is never in `held`, so its release reaches no
/// pane.
#[derive(Debug, Default)]
pub(crate) struct Capture {
    pub(crate) pane: Option<u64>,
    held: Buttons,
}

impl Capture {
    /// A press of `code` over pane `under` (or over no pane); returns the
    /// pane it goes to. While other buttons are held it goes to the pane
    /// that has them, so each release finds its press.
    pub(crate) fn press(&mut self, code: u8, under: Option<u64>) -> Option<u64> {
        // A press of a button already held means its release never came
        // (it was let go outside the app): start over.
        if self.pane.is_none() || self.held.is_empty() || self.held.contains(code) {
            self.pane = under;
            self.held = Buttons::default();
        }
        if self.pane.is_some() {
            self.held.insert(code);
        }
        self.pane
    }

    /// A press of `code` is coming. When `code` is already held its release
    /// never came (it was let go outside the app, or while a system gesture
    /// had the pointer): the capture starts over, and the pane that had it
    /// is returned so its drag can be ended. Called before `press`, and
    /// also for a press the chrome takes.
    pub(crate) fn start_over(&mut self, code: u8) -> Option<u64> {
        if self.held.contains(code) {
            std::mem::take(self).pane
        } else {
            None
        }
    }

    /// The releases of every held button will not come (the window lost
    /// focus): drop the capture, returning the pane that had it.
    pub(crate) fn drop_all(&mut self) -> Option<u64> {
        std::mem::take(self).pane
    }

    /// A release of `code`; the pane its press went to, if one did.
    pub(crate) fn release(&mut self, code: u8) -> Option<u64> {
        if !self.held.remove(code) {
            return None;
        }
        let pane = self.pane;
        if self.held.is_empty() {
            self.pane = None;
        }
        pane
    }

    /// The pane `id` is gone: releases meant for it go nowhere.
    pub(crate) fn forget(&mut self, id: u64) {
        if self.pane == Some(id) {
            *self = Capture::default();
        }
    }
}
