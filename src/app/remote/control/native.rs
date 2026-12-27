//! What macOS shows and does while a phone may control this Mac: a sign in the menu bar
//! that stops it with one click, which is there also while another app is in front, and
//! keys that do the same from anywhere.

use std::cell::RefCell;
use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::OnceLock;

use objc2::encode::{Encode, Encoding};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, ClassBuilder, Sel};
use objc2::{class, msg_send, msg_send_id, sel};
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;
use crate::remote::Event;
use crate::remote::control::STOP_KEYS;
use crate::remote::hands::{Point, keys::Keyboard, post};
use crate::webview::nsstring;

/// The signs that are up. All of it is of the main thread.
#[derive(Default)]
pub(in crate::app::remote) struct Signs {
    item: Option<Item>,
    keys: Option<HotKey>,
    /// Another program has them, which was said.
    taken: bool,
}

thread_local! {
    /// What stops it, for those whom macOS calls.
    static STOP: RefCell<Option<EventLoopProxy<UserEvent>>> = const { RefCell::new(None) };
}

fn stop() {
    STOP.with_borrow(|proxy| {
        if let Some(proxy) = proxy {
            let _ = proxy.send_event(UserEvent::Remote(Event::StopControl));
        }
    });
}

fn stops_with(proxy: &EventLoopProxy<UserEvent>) {
    STOP.with_borrow_mut(|stop| *stop = Some(proxy.clone()));
}

impl Signs {
    /// Says it in the menu bar, or takes that away.
    pub(super) fn show(&mut self, says: Option<&str>, proxy: &EventLoopProxy<UserEvent>) {
        match (says, &self.item) {
            (None, _) => self.item = None,
            (Some(says), Some(item)) if (&*item.says, item.keys) == (says, self.keys.is_some()) => {}
            (Some(says), _) => {
                stops_with(proxy);
                self.item = None;
                self.item = Item::new(says, self.keys.is_some());
            }
        }
    }

    /// The keys are taken only while there is something to stop.
    pub(super) fn keys(&mut self, on: bool, proxy: &EventLoopProxy<UserEvent>) {
        if !on {
            (self.keys, self.taken) = (None, false);
        } else if self.keys.is_none() {
            stops_with(proxy);
            self.keys = HotKey::new();
            if self.keys.is_none() && !std::mem::replace(&mut self.taken, true) {
                eprintln!("nyx: {STOP_KEYS} does not stop the phones: another program has these keys");
            }
        }
    }

    pub(super) fn has_keys(&self) -> bool {
        self.keys.is_some()
    }
}

/// One in the menu bar, which is gone when this is dropped.
struct Item {
    item: Retained<AnyObject>,
    says: String,
    /// It names them.
    keys: bool,
    _target: Retained<AnyObject>,
}

impl Item {
    fn new(says: &str, keys: bool) -> Option<Self> {
        // SAFETY: AppKit's messages with the types it declares, on the main thread. A
        // button does not keep its target, so this does.
        unsafe {
            let bar: Retained<AnyObject> = msg_send_id![class!(NSStatusBar), systemStatusBar];
            // As wide as what is in it.
            let item: Retained<AnyObject> = msg_send_id![&bar, statusItemWithLength: -1.0f64];
            let button: Option<Retained<AnyObject>> = msg_send_id![&item, button];
            let button = button?;
            let target: Retained<AnyObject> = msg_send_id![target_class()?, new];
            let red: Retained<AnyObject> = msg_send_id![class!(NSColor), systemRedColor];
            // Short, as macOS hides one that finds no room; who it is shows under the pointer.
            let title = nsstring("● Phone control · Stop");
            let look: Retained<AnyObject> = msg_send_id![class!(NSDictionary), dictionaryWithObject: &*red, forKey: &*nsstring("NSColor")];
            let title: Retained<AnyObject> = msg_send_id![msg_send_id![class!(NSAttributedString), alloc], initWithString: &*title, attributes: &*look];
            let _: () = msg_send![&button, setAttributedTitle: &*title];
            let _: () = msg_send![&button, setToolTip: &*nsstring(&if keys { format!("{says}. Click to stop it, or press {STOP_KEYS}.") } else { format!("{says}. Click to stop it.") })];
            let _: () = msg_send![&button, setTarget: &*target];
            let _: () = msg_send![&button, setAction: sel!(stopPhones:)];
            Some(Self { item, says: says.into(), keys, _target: target })
        }
    }
}

impl Drop for Item {
    fn drop(&mut self) {
        // SAFETY: as above.
        unsafe {
            let bar: Retained<AnyObject> = msg_send_id![class!(NSStatusBar), systemStatusBar];
            let _: () = msg_send![&bar, removeStatusItem: &*self.item];
        }
    }
}

fn target_class() -> Option<&'static AnyClass> {
    static CLASS: OnceLock<Option<&'static AnyClass>> = OnceLock::new();
    extern "C" fn pressed(_this: &AnyObject, _sel: Sel, _sender: *mut AnyObject) {
        stop();
    }
    *CLASS.get_or_init(|| {
        let mut builder = ClassBuilder::new("NyXStopPhones", class!(NSObject))?;
        // SAFETY: an action takes who sent it, and gives nothing.
        unsafe { builder.add_method(sel!(stopPhones:), pressed as extern "C" fn(_, _, _)) };
        Some(builder.register())
    })
}

#[repr(C)]
#[derive(Clone, Copy)]
struct KeyId {
    signature: u32,
    id: u32,
}

#[repr(C)]
struct EventKind {
    class: u32,
    kind: u32,
}

#[link(name = "Carbon", kind = "framework")]
unsafe extern "C" {
    fn GetApplicationEventTarget() -> *mut c_void;
    fn InstallEventHandler(target: *mut c_void, handler: extern "C" fn(*mut c_void, *mut c_void, *mut c_void) -> i32, count: usize, kinds: *const EventKind, data: *mut c_void, made: *mut *mut c_void) -> i32;
    fn RegisterEventHotKey(code: u32, modifiers: u32, id: KeyId, target: *mut c_void, options: u32, made: *mut *mut c_void) -> i32;
    fn UnregisterEventHotKey(key: *mut c_void) -> i32;
}

const KEYBOARD: u32 = u32::from_be_bytes(*b"keyb");
const PRESSED: u32 = 5;
/// The key of the full stop where no keyboard says which it is, and ⌃⌥⌘ and ⇧ as Carbon
/// counts them.
const STOP_CODE: u16 = 47;
const STOP_MODS: u32 = 0x1000 | 0x0800 | 0x0100;
const SHIFT: u32 = 0x0200;

/// The key that has the full stop, and what is held down with it: on a French keyboard
/// it is another one than on an American one, and takes ⇧.
fn stop_key(keyboard: &Keyboard) -> (u32, u32) {
    let key = keyboard.0.iter().filter(|(gives, ..)| *gives == '.').min_by_key(|(.., shift)| *shift);
    let (code, shift) = key.map_or((STOP_CODE, false), |(_, code, shift)| (*code, *shift));
    (code.into(), if shift { STOP_MODS | SHIFT } else { STOP_MODS })
}

extern "C" fn key_pressed(_next: *mut c_void, _event: *mut c_void, _data: *mut c_void) -> i32 {
    // NyX has no other key of this kind.
    stop();
    0
}

/// Keys that NyX gets whichever app is in front, until this is dropped. That takes no
/// permission.
struct HotKey(*mut c_void);

impl HotKey {
    /// `None` when another program has them.
    fn new() -> Option<Self> {
        static HEARS: OnceLock<bool> = OnceLock::new();
        let (code, mods) = stop_key(&Keyboard::now());
        // SAFETY: documented calls on the main thread; the handler lives as long as NyX.
        unsafe {
            let target = GetApplicationEventTarget();
            let hears = *HEARS.get_or_init(|| {
                let kind = EventKind { class: KEYBOARD, kind: PRESSED };
                InstallEventHandler(target, key_pressed, 1, &kind, null_mut(), null_mut()) == 0
            });
            let mut key = null_mut();
            let failed = RegisterEventHotKey(code, mods, KeyId { signature: u32::from_be_bytes(*b"NyXS"), id: 1 }, target, 0, &mut key);
            if !hears || failed != 0 || key.is_null() {
                return None;
            }
            Some(Self(key))
        }
    }
}

impl Drop for HotKey {
    fn drop(&mut self) {
        // SAFETY: registered once, and taken back once.
        unsafe { UnregisterEventHotKey(self.0) };
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct NsPoint {
    x: f64,
    y: f64,
}

// SAFETY: as AppKit declares it.
unsafe impl Encode for NsPoint {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}

/// The window that a click at `at` would hit, of whichever app.
pub(super) fn window_at(at: Point) -> Option<i64> {
    // AppKit counts from the bottom left corner of the main screen.
    let height = post::screen(post::main_screen()).h;
    let at = NsPoint { x: at.0, y: height - at.1 };
    // SAFETY: a class method that takes a point and a window number; 0 is for all of
    // them.
    let number: isize = unsafe { msg_send![class!(NSWindow), windowNumberAtPoint: at, belowWindowWithWindowNumber: 0isize] };
    (number > 0).then_some(number as i64)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_keys_that_stop_it_are_those_of_this_keyboard() {
        assert_eq!(stop_key(&Keyboard(vec![('.', 47, false), ('>', 47, true)])), (47, 0x1900));
        assert_eq!(stop_key(&Keyboard(vec![(';', 43, false), ('.', 43, true)])), (43, 0x1b00));
        assert_eq!(stop_key(&Keyboard::default()).0, 47);
    }
}
