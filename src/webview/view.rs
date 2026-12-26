//! The view of a web pane's page, drawn by one engine or the other. The app
//! holds these and does not ask which it is, but where only one can do a
//! thing.

use objc2::runtime::AnyObject;

use super::Frame;
use super::browser::{Browser, Fetching, State};
use super::chrome::Chrome;
use super::pilotover::Over;
use crate::browsing::Engine;
use crate::webpictures::Wait;

pub enum View {
    WebKit(Browser),
    Chrome(Chrome),
}

/// The same method of whichever it is.
macro_rules! both {
    ($($(#[$doc:meta])* fn $name:ident(&self $(, $arg:ident: $of:ty)*) $(-> $gives:ty)?;)*) => {
        $($(#[$doc])* pub fn $name(&self $(, $arg: $of)*) $(-> $gives)? {
            match self {
                View::WebKit(view) => view.$name($($arg),*),
                View::Chrome(view) => view.$name($($arg),*),
            }
        })*
    };
}

/// A method only WebKit has something to do for; what there is instead.
macro_rules! webkit {
    ($($(#[$doc:meta])* fn $name:ident(&self $(, $arg:ident: $of:ty)*) $(-> $gives:ty = $else:expr)?;)*) => {
        $($(#[$doc])* pub fn $name(&self $(, $arg: $of)*) $(-> $gives)? {
            match self {
                View::WebKit(view) => { view.$name($($arg),*) }
                View::Chrome(_) => { $($else)? }
            }
        })*
    };
}

impl View {
    both! {
        fn place(&self, content: &AnyObject, frame: Option<Frame>);
        fn visible(&self) -> bool;
        /// How large the page is, in points, in sight or not.
        fn size(&self) -> (f64, f64);
        fn load(&self, url: &str);
        fn load_made(&self, url: &str);
        fn back(&self);
        fn forward(&self);
        fn reload(&self);
        fn stop(&self);
        fn state(&self) -> State;
        fn fetching(&self) -> Fetching;
        fn rests(&self) -> bool;
        fn eval(&self, tag: u64, script: &str, gesture: bool);
        fn shot(&self, tag: u64);
        fn watch(&self, tag: u64, wait: Wait);
        fn unwatch(&self);
        fn take_keys(&self);
        fn give_keys(&self, content: &AnyObject);
        fn has_keys(&self) -> bool;
        fn set_zoom(&self, zoom: f64);
        fn host(&self) -> Option<String>;
        fn find(&self, text: &str, forward: bool);
        fn find_clear(&self);
        fn is_dead(&self) -> bool;
        fn source(&self, tag: u64);
        fn rules(&self, on: bool);
        /// A view over it for Pilot.
        fn pilot_over(&self) -> Option<Over>;
        /// Pilot has the mouse: the page is not told where that moves.
        fn mouse_away(&self, on: bool);
    }

    webkit! {
        /// Chrome's pages are held to nothing the person was asked about:
        /// there an agent acts without asking (see `browsing::Engine`).
        fn guard(&self, hosts: Option<&[String]>);
        fn allow_form(&self, to: Option<&str>);
        fn acts(&self);
        fn acts_inside(&self);
        /// Chrome's do so always.
        fn works_unseen(&self);
        fn rests_unseen(&self);
        /// Chrome's never have the whole screen, nor two fingers' zoom.
        fn is_full(&self) -> bool = false;
        fn leave_full(&self);
        fn unpinch(&self);
        /// Nor a window to print from, or an inspector.
        fn print(&self) -> bool = false;
        fn print_asked(&self, id: u64) -> bool = { let _ = id; false };
        fn end_prints(&self);
        fn set_inspectable(&self, on: bool) -> bool = { let _ = on; false };
        fn inspect(&self) -> bool = false;
        fn undock(&self) -> bool = false;
        /// Only the address is kept between runs.
        fn state_bytes(&self) -> Option<Vec<u8>> = None;
        fn restore_state(&self, bytes: &[u8]) -> bool = { let _ = bytes; false };
    }

    /// The person took over: of a click or a key of an agent, which goes to the
    /// page in parts, no more is done. In WebKit the page sees to that itself
    /// (see `pagescript::halt`).
    pub fn halt(&self) {
        if let View::Chrome(view) = self {
            view.halt();
        }
    }

    pub fn engine(&self) -> Engine {
        match self {
            View::WebKit(_) => Engine::WebKit,
            View::Chrome(_) => Engine::Chrome,
        }
    }

    /// Whether an agent drives: Chrome's picture shows what changes then.
    pub fn driven(&self, on: bool) {
        if let View::Chrome(view) = self {
            view.driven(on);
        }
    }
}
