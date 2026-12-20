//! The blur of what shows through the window.
//!
//! The window server's own blur (`CGSSetWindowBackgroundBlurRadius`) covers
//! the window's old, tighter shape, while macOS 26 clips the content to a
//! rounder one: the blurred desktop then shows as a light sliver outside each
//! corner. So the blur is a layer of ours instead, under the content and
//! clipped with it: the kind of layer `NSVisualEffectView` uses to blur what
//! is behind a window, with our radius.

use std::ffi::c_void;

use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyClass, AnyObject};
use objc2::{class, msg_send, msg_send_id, sel};
use objc2_app_kit::NSView;

unsafe extern "C" {
    fn objc_getAssociatedObject(object: *const AnyObject, key: *const c_void) -> *mut AnyObject;
    fn objc_setAssociatedObject(
        object: *const AnyObject,
        key: *const c_void,
        value: *const AnyObject,
        policy: usize,
    );
}

/// Its address is the key the window keeps its blur view under.
static VIEW_KEY: u8 = 0;
const RETAIN_NONATOMIC: usize = 1;
/// `NSViewWidthSizable | NSViewHeightSizable`.
const FILLS_PARENT: usize = 2 | 16;
/// `NSWindowBelow`.
const BELOW: isize = -1;

/// Blurs what is behind the window of `content` (its content view) by
/// `radius` points; 0 for none. False if this macOS cannot, and nothing was
/// done. Call on the main thread.
pub fn set_radius(content: &NSView, radius: f32) -> bool {
    // SAFETY: on the main thread, as the caller promises; the messages are
    // sent to objects of the classes named, with the argument types AppKit
    // and Core Animation declare for them.
    unsafe {
        let Some(window) = content.window() else {
            return false;
        };
        let window: &AnyObject = &window;
        let key = (&raw const VIEW_KEY).cast::<c_void>();
        let view = match Retained::retain(objc_getAssociatedObject(window, key)) {
            Some(view) => view,
            None => {
                let Some(view) = install(content) else {
                    return false;
                };
                objc_setAssociatedObject(window, key, &*view, RETAIN_NONATOMIC);
                view
            }
        };
        // The window server draws the blur and clips it only to that old
        // shape, not with the content: round it here, as the content is.
        let layer: Retained<AnyObject> = msg_send_id![&view, layer];
        let _: () = msg_send![&layer, setCornerRadius: corner_radius(window)];
        let on = radius >= 0.5;
        if on {
            let Some(blur) = gaussian(radius) else {
                return false;
            };
            let filters: Retained<AnyObject> = msg_send_id![class!(NSArray), arrayWithObject: &*blur];
            let _: () = msg_send![&layer, setFilters: &*filters];
            let _: () = msg_send![&layer, setScale: scale(radius)];
        }
        let _: () = msg_send![&view, setHidden: !on];
        true
    }
}

/// Radius the content of `window` (an `NSWindow`) is clipped to at its
/// corners, in points.
unsafe fn corner_radius(window: &AnyObject) -> f64 {
    /// What macOS 26 gives a window with a title bar and no toolbar.
    const USUAL: f64 = 16.0;
    unsafe {
        let known: bool = msg_send![window, respondsToSelector: sel!(_cornerRadius)];
        if !known {
            return USUAL;
        }
        let radius: f64 = msg_send![window, _cornerRadius];
        if radius.is_finite() { radius.clamp(0.0, 64.0) } else { USUAL }
    }
}

/// A view of the whole window under `content`, whose layer shows what is
/// behind the window.
unsafe fn install(content: &NSView) -> Option<Retained<AnyObject>> {
    unsafe {
        let backdrop = AnyClass::get("CABackdropLayer")?;
        let aware: bool =
            msg_send![backdrop, instancesRespondToSelector: sel!(setWindowServerAware:)];
        if !aware || AnyClass::get("CAFilter").is_none() {
            return None;
        }
        let frame = content.superview()?;
        let layer: Retained<AnyObject> = msg_send_id![backdrop, layer];
        // Without it the layer shows the window's own content under it,
        // which is nothing.
        let _: () = msg_send![&layer, setWindowServerAware: true];
        let _: () = msg_send![&layer, setMasksToBounds: true];
        let continuous: Retained<AnyObject> =
            msg_send_id![class!(NSString), stringWithUTF8String: c"continuous".as_ptr()];
        let _: () = msg_send![&layer, setCornerCurve: &*continuous];

        let alloc: Allocated<AnyObject> = msg_send_id![class!(NSView), alloc];
        let view: Retained<AnyObject> = msg_send_id![alloc, initWithFrame: frame.bounds()];
        let _: () = msg_send![&view, setLayer: &*layer];
        let _: () = msg_send![&view, setWantsLayer: true];
        let _: () = msg_send![&view, setAutoresizingMask: FILLS_PARENT];
        // Under the content, which so keeps every click.
        let _: () = msg_send![&frame, addSubview: &*view, positioned: BELOW, relativeTo: content];
        Some(view)
    }
}

/// A Gaussian blur filter of `radius` points.
unsafe fn gaussian(radius: f32) -> Option<Retained<AnyObject>> {
    unsafe {
        let class = AnyClass::get("CAFilter")?;
        let string = |s: &std::ffi::CStr| -> Retained<AnyObject> {
            msg_send_id![class!(NSString), stringWithUTF8String: s.as_ptr()]
        };
        let filter: Option<Retained<AnyObject>> =
            msg_send_id![class, filterWithType: &*string(c"gaussianBlur")];
        let filter = filter?;
        let radius: Retained<AnyObject> =
            msg_send_id![class!(NSNumber), numberWithDouble: f64::from(radius)];
        let yes: Retained<AnyObject> = msg_send_id![class!(NSNumber), numberWithBool: true];
        let _: () = msg_send![&filter, setValue: &*radius, forKey: &*string(c"inputRadius")];
        // Blur up to the window's edge without fading to clear there.
        let _: () = msg_send![&filter, setValue: &*yes, forKey: &*string(c"inputNormalizeEdges")];
        Some(filter)
    }
}

/// How much smaller than the window the picture to blur is taken: a wide
/// blur hides the loss and costs less; a narrow one would show it.
fn scale(radius: f32) -> f64 {
    match radius {
        r if r >= 24.0 => 0.125,
        r if r >= 12.0 => 0.25,
        r if r >= 6.0 => 0.5,
        _ => 1.0,
    }
}
