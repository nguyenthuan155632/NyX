//! The floating panel shown while one talks to NyX from any app. It takes
//! neither the keys nor clicks, and is over all apps, on every Space.

use objc2::encode::{Encode, Encoding};
use objc2::rc::{Allocated, Retained};
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send, msg_send_id};

use crate::voice::global::View;
use crate::webview::{Frame, nsstring};

const WIDTH: f64 = 460.0;
const HEIGHT: f64 = 100.0;
const PAD: f64 = 18.0;
/// Between it and the bottom of the screen, or the Dock.
const BELOW: f64 = 72.0;

/// `NSWindowStyleMaskNonactivatingPanel`, which is borderless otherwise.
const NONACTIVATING: usize = 1 << 7;
const BUFFERED: usize = 2;
/// `NSStatusWindowLevel`: over what floats, under menus.
const LEVEL: isize = 25;
/// On all Spaces, where it does not move with them, not among the windows
/// ⌘` goes through, and beside an app that fills the screen.
const EVERYWHERE: usize = 1 | 1 << 4 | 1 << 6 | 1 << 8;
/// `NSVisualEffectMaterialHUDWindow`.
const MATERIAL: isize = 13;
/// Blurs though NyX is not the active app.
const ACTIVE: isize = 1;
const CUT_END: usize = 4;

/// Made when it is first shown. Hidden, it draws nothing and has no timer.
#[derive(Default)]
pub(super) struct Hud {
    parts: Option<Parts>,
    shown: Option<View>,
    /// It is to be placed again: the mouse may be on another screen now.
    moved: bool,
}

struct Parts {
    panel: Retained<AnyObject>,
    head: Retained<AnyObject>,
    words: Retained<AnyObject>,
    hint: Retained<AnyObject>,
}

impl Hud {
    /// What it shows next begins anew, on the screen with the mouse.
    pub(super) fn anew(&mut self) {
        self.moved = true;
    }

    /// Shows `view`, or hides the panel. On the main thread.
    pub(super) fn show(&mut self, view: Option<View>) {
        let place = view.is_some() && (std::mem::take(&mut self.moved) || self.shown.is_none());
        if self.shown == view && !place {
            return;
        }
        match &view {
            Some(view) => {
                let parts = self.parts.get_or_insert_with(Parts::new);
                parts.fill(view);
                if place {
                    parts.appear();
                }
            }
            None => {
                if let Some(parts) = &self.parts {
                    parts.hide();
                }
            }
        }
        self.shown = view;
    }
}

impl Drop for Hud {
    fn drop(&mut self) {
        self.show(None);
    }
}

/// For the lines around the words: less than those, and still easy to read.
fn quiet() -> Retained<AnyObject> {
    // SAFETY: a colour from two CGFloats.
    unsafe { msg_send_id![class!(NSColor), colorWithWhite: 1.0f64, alpha: 0.7f64] }
}

/// A label `lines` high at `frame`.
///
/// # Safety
/// On the main thread.
unsafe fn label(frame: Frame, size: f64, lines: isize, on: &AnyObject) -> Retained<AnyObject> {
    unsafe {
        let label: Retained<AnyObject> = if lines == 1 {
            msg_send_id![class!(NSTextField), labelWithString: &*nsstring("")]
        } else {
            msg_send_id![class!(NSTextField), wrappingLabelWithString: &*nsstring("")]
        };
        let _: () = msg_send![&label, setFrame: frame];
        let font: Retained<AnyObject> = msg_send_id![class!(NSFont), systemFontOfSize: size];
        let _: () = msg_send![&label, setFont: &*font];
        let _: () = msg_send![&label, setMaximumNumberOfLines: lines];
        let _: () = msg_send![&label, setSelectable: Bool::NO];
        if lines == 1 {
            let _: () = msg_send![&label, setLineBreakMode: CUT_END];
        }
        let _: () = msg_send![on, addSubview: &*label];
        label
    }
}

impl Parts {
    fn new() -> Parts {
        // SAFETY: on the main thread; plain messages to new AppKit objects,
        // with the documented types.
        unsafe {
            let size = Frame { x: 0.0, y: 0.0, w: WIDTH, h: HEIGHT };
            let panel: Allocated<AnyObject> = msg_send_id![class!(NSPanel), alloc];
            let panel: Retained<AnyObject> =
                msg_send_id![panel, initWithContentRect: size, styleMask: NONACTIVATING, backing: BUFFERED, defer: Bool::YES];
            // Ours to let go.
            let _: () = msg_send![&panel, setReleasedWhenClosed: Bool::NO];
            // A panel hides with its app otherwise, which is mostly not in
            // front here.
            let _: () = msg_send![&panel, setHidesOnDeactivate: Bool::NO];
            // Shown while NyX is hidden (⌘H), one that hides with it would
            // bring all of NyX's windows back.
            let _: () = msg_send![&panel, setCanHide: Bool::NO];
            let _: () = msg_send![&panel, setLevel: LEVEL];
            let _: () = msg_send![&panel, setCollectionBehavior: EVERYWHERE];
            let _: () = msg_send![&panel, setIgnoresMouseEvents: Bool::YES];
            let _: () = msg_send![&panel, setExcludedFromWindowsMenu: Bool::YES];
            let _: () = msg_send![&panel, setOpaque: Bool::NO];
            let clear: Retained<AnyObject> = msg_send_id![class!(NSColor), clearColor];
            let _: () = msg_send![&panel, setBackgroundColor: &*clear];
            // Dark in both modes, as NyX is.
            let dark: Option<Retained<AnyObject>> = msg_send_id![class!(NSAppearance), appearanceNamed: &*nsstring("NSAppearanceNameVibrantDark")];
            let _: () = msg_send![&panel, setAppearance: dark.as_deref()];

            let back: Allocated<AnyObject> = msg_send_id![class!(NSVisualEffectView), alloc];
            let back: Retained<AnyObject> = msg_send_id![back, initWithFrame: size];
            let _: () = msg_send![&back, setMaterial: MATERIAL];
            let _: () = msg_send![&back, setState: ACTIVE];
            let _: () = msg_send![&back, setWantsLayer: Bool::YES];
            let layer: Option<Retained<AnyObject>> = msg_send_id![&back, layer];
            if let Some(layer) = layer {
                let _: () = msg_send![&layer, setCornerRadius: 16.0f64];
                let _: () = msg_send![&layer, setMasksToBounds: Bool::YES];
            }
            let _: () = msg_send![&panel, setContentView: &*back];

            let line = |y, h| Frame { x: PAD, y, w: WIDTH - 2.0 * PAD, h };
            let head = label(line(74.0, 16.0), 12.0, 1, &back);
            let words = label(line(30.0, 40.0), 15.0, 2, &back);
            let hint = label(line(10.0, 15.0), 11.0, 1, &back);
            let _: () = msg_send![&hint, setTextColor: &*quiet()];
            Parts { panel, head, words, hint }
        }
    }

    fn fill(&self, view: &View) {
        // SAFETY: on the main thread; labels and colours of AppKit.
        unsafe {
            let color: Retained<AnyObject> = if view.live { msg_send_id![class!(NSColor), systemRedColor] } else { quiet() };
            let _: () = msg_send![&self.head, setTextColor: &*color];
            for (label, text) in [(&self.head, &view.head), (&self.words, &view.words), (&self.hint, &view.hint)] {
                let _: () = msg_send![label, setStringValue: &*nsstring(text)];
            }
        }
    }

    /// In front of all apps, without making NyX the active one.
    fn appear(&self) {
        // SAFETY: on the main thread.
        unsafe {
            if let Some(frame) = place(&screens(), mouse()) {
                let _: () = msg_send![&self.panel, setFrame: frame, display: Bool::NO];
            }
            let _: () = msg_send![&self.panel, orderFrontRegardless];
        }
    }

    fn hide(&self) {
        // SAFETY: on the main thread.
        unsafe {
            let _: () = msg_send![&self.panel, orderOut: Option::<&AnyObject>::None];
        }
    }
}

/// A place on the screens, from the bottom left of the first one.
#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct Point {
    x: f64,
    y: f64,
}

// SAFETY: laid out as CGPoint, two CGFloats.
unsafe impl Encode for Point {
    const ENCODING: Encoding = Encoding::Struct("CGPoint", &[f64::ENCODING, f64::ENCODING]);
}

fn mouse() -> Point {
    // SAFETY: a class property, which is an NSPoint.
    unsafe { msg_send![class!(NSEvent), mouseLocation] }
}

/// Each screen, and what the menu bar and the Dock leave of it.
fn screens() -> Vec<(Frame, Frame)> {
    // SAFETY: on the main thread; an array of NSScreens.
    unsafe {
        let all: Retained<AnyObject> = msg_send_id![class!(NSScreen), screens];
        // Not by index: the array is one of Swift's, whose count has another
        // type than NSArray's.
        let each: Retained<AnyObject> = msg_send_id![&all, objectEnumerator];
        std::iter::from_fn(|| -> Option<Retained<AnyObject>> { msg_send_id![&each, nextObject] })
            .map(|screen| (msg_send![&screen, frame], msg_send![&screen, visibleFrame]))
            .collect()
    }
}

/// Where the panel goes: near the bottom of the screen the mouse is on, in
/// the middle.
fn place(screens: &[(Frame, Frame)], mouse: Point) -> Option<Frame> {
    // The top row of a screen counts as its own: the mouse can be there.
    let on = |f: &Frame| (f.x..f.x + f.w).contains(&mouse.x) && mouse.y >= f.y && mouse.y <= f.y + f.h;
    let (_, free) = screens.iter().find(|(whole, _)| on(whole)).or(screens.first())?;
    Some(Frame { x: (free.x + (free.w - WIDTH) / 2.0).round(), y: free.y + BELOW, w: WIDTH, h: HEIGHT })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn it_is_on_the_screen_with_the_mouse() {
        let first = Frame { x: 0.0, y: 0.0, w: 1440.0, h: 900.0 };
        let free = Frame { y: 60.0, h: 815.0, ..first };
        let left = Frame { x: -1920.0, y: 100.0, w: 1920.0, h: 1080.0 };
        let screens = [(first, free), (left, left)];
        let at = |x, y| place(&screens, Point { x, y }).map(|f| (f.x, f.y));
        assert_eq!(at(10.0, 10.0), Some((490.0, 132.0)));
        assert_eq!(at(-5.0, 1180.0), Some((-1190.0, 172.0)));
        assert_eq!(at(9999.0, 0.0), Some((490.0, 132.0)), "on none: the first");
        assert_eq!(place(&[], Point { x: 0.0, y: 0.0 }), None);
    }
}
