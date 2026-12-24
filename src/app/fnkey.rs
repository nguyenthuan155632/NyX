//! Tells the app of the Fn key. winit does not: it has no name for that
//! modifier. A monitor of AppKit's sees each key before any view does, also
//! those a web page or an input method keeps, and only while NyX is the
//! active app; it needs no permission.

use std::cell::Cell;
use std::ptr::NonNull;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{class, msg_send, msg_send_id};

use super::App;
use crate::voice::NOWHERE;
use crate::voice::hold::{FnKey, Kind, Talk, Watch, split};

const KEY_DOWN: usize = 10;
const KEY_UP: usize = 11;
const FLAGS_CHANGED: usize = 12;

thread_local! {
    /// Of the main thread, where AppKit has its events.
    static WATCH: Cell<Watch> = Cell::default();
}

/// Lets `look` see the watch, and keeps what it changes.
fn with_watch(look: impl FnOnce(&mut Watch) -> Option<FnKey>) -> Option<FnKey> {
    let mut watch = WATCH.get();
    let key = look(&mut watch);
    WATCH.set(watch);
    key
}

/// The modifiers that are down now, whoever has the keys.
pub(super) fn flags() -> usize {
    // SAFETY: a class property, which is an NSUInteger.
    unsafe { msg_send![class!(NSEvent), modifierFlags] }
}

/// When the event of `timestamp`, in seconds since the Mac started, happened:
/// a while ago when NyX was busy. One that cannot be right counts as now.
pub(super) fn moment(timestamp: f64) -> Instant {
    // SAFETY: plain messages; the uptime is a double, on the same clock.
    let uptime: f64 = unsafe {
        let info: Retained<AnyObject> = msg_send_id![class!(NSProcessInfo), processInfo];
        msg_send![&info, systemUptime]
    };
    let ago = Some(uptime - timestamp).filter(|ago| (0.0..10.0).contains(ago)).unwrap_or(0.0);
    let now = Instant::now();
    now.checked_sub(Duration::from_secs_f64(ago)).unwrap_or(now)
}

/// Calls `tell` with what the Fn key does and when, from now on. Every event
/// goes on as it came. On the main thread, once.
pub(super) fn watch(tell: impl Fn(FnKey, Instant) + 'static) {
    let seen = RcBlock::new(move |event: NonNull<AnyObject>| -> *mut AnyObject {
        // SAFETY: AppKit passes a live NSEvent of the kinds asked for, which
        // all have a key code and flags.
        let (kind, code, flags): (usize, u16, usize) = unsafe {
            let event = event.as_ref();
            (msg_send![event, type], msg_send![event, keyCode], msg_send![event, modifierFlags])
        };
        let kind = match kind {
            KEY_DOWN => Kind::Down,
            KEY_UP => Kind::Up,
            _ => Kind::Flags,
        };
        if let Some(key) = with_watch(|watch| watch.key(kind, code, flags)) {
            // SAFETY: as above; every event has a timestamp.
            tell(key, moment(unsafe { msg_send![event.as_ref(), timestamp] }));
        }
        event.as_ptr()
    });
    let mask: u64 = 1 << KEY_DOWN | 1 << KEY_UP | 1 << FLAGS_CHANGED;
    // SAFETY: on the main thread; the block has the type AppKit calls it
    // with, and AppKit copies it.
    let monitor: Option<Retained<AnyObject>> =
        unsafe { msg_send_id![class!(NSEvent), addLocalMonitorForEventsMatchingMask: mask, handler: &*seen] };
    // It stays for as long as the app runs.
    std::mem::forget(monitor);
}

impl App {
    /// The Fn key did something `at` that time.
    pub(super) fn fn_key(&mut self, key: FnKey, at: Instant) {
        let talk = self.fn_hold.key(key, at);
        self.fn_talk(talk);
    }

    /// The keys that work in any app went down: with Fn, as F-keys can need
    /// it, they are a chord, which AppKit does not tell of.
    pub(super) fn fn_chord(&mut self, at: Instant) {
        if let Some(key) = with_watch(Watch::other_key) {
            self.fn_key(key, at);
        }
    }

    /// The window lost the keys: macOS does not tell of a key let go after
    /// that.
    pub(super) fn fn_left(&mut self) {
        let talk = self.fn_hold.left(Instant::now());
        self.fn_talk(talk);
    }

    fn fn_talk(&mut self, talk: Option<Talk>) {
        match talk {
            Some(Talk::Nowhere) => self.say(NOWHERE.into()),
            Some(talk) => {
                let what = self.voice.let_go(talk, self.here());
                self.do_voice(what);
            }
            None => {}
        }
    }

    /// A window got the keys, perhaps with Fn down already.
    pub(super) fn fn_look(&mut self) {
        if let Some(key) = with_watch(|watch| watch.look(flags())) {
            self.fn_key(key, Instant::now());
        }
    }

    /// Voice starts once Fn has been held long enough. When to look again,
    /// while it is held.
    pub(super) fn fn_due(&mut self, now: Instant) -> Option<Instant> {
        if self.fn_hold.is_up() {
            return None;
        }
        if self.fn_hold.lost(split(flags()).0) {
            self.fn_key(FnKey::Up, now);
            return None;
        }
        // Not while something else of NyX has the keys, such as an inspector.
        let ready = self.windows.values().any(|w| w.focused);
        let (talk, at) = self.fn_hold.due(now, ready);
        if talk && !self.voice.on() {
            if self.takes_words() {
                let what = self.voice.hold();
                self.do_voice(what);
            } else {
                self.fn_hold.nowhere();
            }
        }
        at
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_event_happened_when_it_says() {
        // What AppKit gives has the types asked for.
        let _ = split(flags());
        let uptime: f64 = unsafe {
            let info: Retained<AnyObject> = msg_send_id![class!(NSProcessInfo), processInfo];
            msg_send![&info, systemUptime]
        };
        let ago = moment(uptime - 2.0).elapsed();
        assert!((2.0..4.0).contains(&ago.as_secs_f64()), "{ago:?}");
        for wrong in [0.0, uptime + 100.0, f64::NAN] {
            assert!(moment(wrong).elapsed() < Duration::from_secs(1), "{wrong}");
        }
    }
}
