//! Whether nobody can be at this Mac: it is locked, somebody else is signed in, or the
//! screen saver runs. A phone would type blindly into the field for the password then.

use std::cell::Cell;
use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, Ordering};

use objc2::rc::{Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, ClassBuilder, Sel};
use objc2::{class, msg_send, msg_send_id, sel};

use crate::webview::nsstring;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGSessionCopyCurrentDictionary() -> *mut AnyObject;
}

/// macOS says only when the screen saver starts and when it ends.
static SAVES: AtomicBool = AtomicBool::new(false);

/// From any thread.
pub fn is_away() -> bool {
    // A thread of the server has no pool of its own, and asks this again and again.
    SAVES.load(Ordering::SeqCst) || autoreleasepool(|_| session_is_away())
}

fn session_is_away() -> bool {
    // SAFETY: the dictionary is ours to release, and one of Foundation as well.
    let session: Option<Retained<AnyObject>> = unsafe { Retained::from_raw(CGSessionCopyCurrentDictionary()) };
    let says = session.map(|session| {
        move |key: &str| -> Option<bool> {
            // SAFETY: a dictionary with words for keys. What is under these is a number.
            unsafe {
                let value: Option<Retained<AnyObject>> = msg_send_id![&session, objectForKey: &*nsstring(key)];
                let value = value?;
                let is: bool = msg_send![&value, isKindOfClass: class!(NSNumber)];
                is.then(|| msg_send![&value, boolValue])
            }
        }
    });
    says.is_none_or(|says| locked(says))
}

/// What `says` of the session means. One that is locked says so, and one that is not
/// says nothing of it.
fn locked(says: impl Fn(&str) -> Option<bool>) -> bool {
    says("CGSSessionScreenIsLocked") == Some(true) || says("kCGSSessionOnConsoleKey") == Some(false) || says("kCGSessionLoginDoneKey") == Some(false)
}

/// Hears from now on when the screen saver starts and ends. On the main thread, as often
/// as one likes.
pub fn watch() {
    // Whoever turns this on sits at the Mac: an end that was missed holds nothing up for good.
    SAVES.store(false, Ordering::SeqCst);
    thread_local!(static WATCHES: Cell<bool> = const { Cell::new(false) });
    if WATCHES.replace(true) {
        return;
    }
    let Some(class) = watcher() else { return };
    // SAFETY: AppKit's messages with the types it declares. The centre does not keep who
    // hears, so that is never let go.
    unsafe {
        let hears: *mut c_void = Retained::into_raw({
            let hears: Retained<AnyObject> = msg_send_id![class, new];
            hears
        })
        .cast();
        let hears = hears.cast::<AnyObject>();
        let centre: Retained<AnyObject> = msg_send_id![class!(NSDistributedNotificationCenter), defaultCenter];
        for name in [STARTS, "com.apple.screensaver.didstop"] {
            // At once, also while another app is in front.
            let _: () = msg_send![&centre, addObserver: hears, selector: sel!(saver:), name: &*nsstring(name), object: std::ptr::null::<AnyObject>(), suspensionBehavior: 4usize];
        }
    }
}

const STARTS: &str = "com.apple.screensaver.didstart";

fn heard(name: &str) {
    SAVES.store(name == STARTS, Ordering::SeqCst);
}

fn watcher() -> Option<&'static AnyClass> {
    extern "C" fn saver(_this: &AnyObject, _sel: Sel, notice: *mut AnyObject) {
        if notice.is_null() {
            return;
        }
        // SAFETY: a notice has a name.
        let name: Retained<AnyObject> = unsafe { msg_send_id![notice, name] };
        if let Some(name) = crate::webview::ns_text(&name) {
            heard(&name);
        }
    }
    let mut builder = ClassBuilder::new("NyXSeesSaver", class!(NSObject))?;
    // SAFETY: it takes the notice, and gives nothing.
    unsafe { builder.add_method(sel!(saver:), saver as extern "C" fn(_, _, _)) };
    Some(builder.register())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_mac_that_is_locked_or_of_somebody_else_now_is_away() {
        let of = |all: &'static [(&str, bool)]| locked(|key| all.iter().find(|(name, _)| *name == key).map(|(_, is)| *is));
        assert!(!of(&[("kCGSSessionOnConsoleKey", true), ("kCGSessionLoginDoneKey", true)]));
        assert!(of(&[("kCGSSessionOnConsoleKey", true), ("kCGSessionLoginDoneKey", true), ("CGSSessionScreenIsLocked", true)]));
        assert!(of(&[("kCGSSessionOnConsoleKey", false), ("kCGSessionLoginDoneKey", true)]), "somebody else is signed in now");
        assert!(of(&[("kCGSessionLoginDoneKey", false)]), "the login window");
    }

    #[test]
    fn a_screen_saver_counts_from_its_start_to_its_end() {
        heard(STARTS);
        assert!(is_away());
        heard("com.apple.screensaver.didstop");
        assert!(!SAVES.load(Ordering::SeqCst));
        // What macOS says of now can be read, whatever it is.
        is_away();
    }
}
