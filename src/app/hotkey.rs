//! The keys that work in any app, from Carbon's hot keys: the one way to
//! hear of them, down and up, that needs no permission. No other key is
//! seen.

use std::ffi::c_void;
use std::ptr::null_mut;
use std::time::Instant;

use super::fnkey::moment;
use crate::voice::hotkey::Combo;

type Status = i32;
type Handler = extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> Status;

#[repr(C)]
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct HotKeyId {
    signature: u32,
    id: u32,
}

#[repr(C)]
struct EventType {
    class: u32,
    kind: u32,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(target: *mut c_void, handler: Handler, count: usize, types: *const EventType, data: *mut c_void, out: *mut *mut c_void) -> Status;
    fn RemoveEventHandler(handler: *mut c_void) -> Status;
    fn RegisterEventHotKey(code: u32, modifiers: u32, id: HotKeyId, target: *mut c_void, options: u32, out: *mut *mut c_void) -> Status;
    fn UnregisterEventHotKey(key: *mut c_void) -> Status;
    fn GetEventKind(event: *mut c_void) -> u32;
    fn GetEventTime(event: *mut c_void) -> f64;
    fn GetEventParameter(event: *mut c_void, name: u32, kind: u32, actual: *mut u32, size: usize, actual_size: *mut usize, out: *mut c_void) -> Status;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceKeyState(state: i32, code: u16) -> bool;
}

/// `kCGEventSourceStateCombinedSessionState`.
const SESSION: i32 = 0;

/// Whether the key of `combo` is down now, whoever has the keys, as far as
/// macOS tells.
pub(super) fn key_down(combo: Combo) -> bool {
    // SAFETY: a plain question; the code is one of `Combo`'s, all below 128.
    unsafe { CGEventSourceKeyState(SESSION, combo.code as u16) }
}

const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const PRESSED: u32 = 5;
const RELEASED: u32 = 6;
const DIRECT_OBJECT: u32 = u32::from_be_bytes(*b"----");
const HOT_KEY_ID: u32 = u32::from_be_bytes(*b"hkid");
const NOT_HANDLED: Status = -9874;
/// Another app has the keys for itself.
pub(super) const TAKEN: Status = -9878;
/// Fails when another app has the keys for itself, and keeps them from
/// later ones: two that hear the same words would both be billed.
const EXCLUSIVE: u32 = 1;
const OURS: HotKeyId = HotKeyId { signature: u32::from_be_bytes(*b"NyXv"), id: 1 };

/// Called with whether the keys went down, and when.
type Tell = Box<dyn Fn(bool, Instant)>;

/// The keys, for as long as it lives. Of the main thread.
pub(super) struct HotKey {
    key: *mut c_void,
    handler: *mut c_void,
    /// What the handler was given.
    tell: *mut Tell,
}

impl HotKey {
    /// Calls `tell` with each press and release of `combo` from now on. The
    /// error is macOS's number for it.
    pub(super) fn register(combo: Combo, tell: impl Fn(bool, Instant) + 'static) -> Result<HotKey, i32> {
        let tell: *mut Tell = Box::into_raw(Box::new(Box::new(tell)));
        // What there is so far is taken back when a step fails.
        let mut made = HotKey { key: null_mut(), handler: null_mut(), tell };
        let types = [PRESSED, RELEASED].map(|kind| EventType { class: KEYBOARD, kind });
        // SAFETY: on the main thread, with the types of Carbon's headers;
        // `tell` lives until the handler is removed.
        unsafe {
            let target = GetApplicationEventTarget();
            let status = InstallEventHandler(target, handle, types.len(), types.as_ptr(), tell.cast(), &mut made.handler);
            if status != 0 {
                return Err(status);
            }
            match RegisterEventHotKey(combo.code, combo.modifiers, OURS, target, EXCLUSIVE, &mut made.key) {
                0 => Ok(made),
                status => Err(status),
            }
        }
    }
}

impl Drop for HotKey {
    fn drop(&mut self) {
        // SAFETY: what `register` made, each once; without its handler
        // nothing uses `tell`.
        unsafe {
            if !self.key.is_null() {
                UnregisterEventHotKey(self.key);
            }
            if !self.handler.is_null() {
                RemoveEventHandler(self.handler);
            }
            drop(Box::from_raw(self.tell));
        }
    }
}

extern "C" fn handle(_next: *mut c_void, event: *mut c_void, tell: *mut c_void) -> Status {
    let mut id = HotKeyId::default();
    // SAFETY: Carbon passes a live event of the kinds asked for, whose direct
    // object is the id of the keys, and the `tell` given to it.
    unsafe {
        let status = GetEventParameter(event, DIRECT_OBJECT, HOT_KEY_ID, null_mut(), size_of::<HotKeyId>(), null_mut(), (&raw mut id).cast());
        if status != 0 || id != OURS {
            return NOT_HANDLED;
        }
        let tell = &*tell.cast::<Tell>();
        tell(GetEventKind(event) == PRESSED, moment(GetEventTime(event)));
    }
    0
}
