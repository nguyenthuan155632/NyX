//! Takes the steps of a hand: each becomes an event of CoreGraphics, as if it came
//! from the mouse or the keyboard. macOS drops them all unless NyX has the Accessibility
//! permission. Not for the thread of the windows: it rests between them.

use std::ffi::c_void;
use std::ptr::null;
use std::sync::Mutex;
use std::sync::atomic::Ordering;
use std::time::Duration;

use nyx_remote::{LookButton, LookMods};
use objc2::rc::Retained;
use objc2::runtime::{AnyObject, Bool};
use objc2::{class, msg_send_id};

use super::keys::Stroke;
use super::{Frame, Point, Step};
use crate::remote::control::{Permit, STOPPED};

/// Of the macros of CoreGraphics, by what they are for.
const HID: u32 = 0;
const PRIVATE: i32 = -1;
const PIXELS: u32 = 0;
const CLICKS: u32 = 1;
const BUTTON: u32 = 3;
const MOVED: u32 = 5;

#[repr(C)]
#[derive(Clone, Copy)]
struct CgPoint {
    x: f64,
    y: f64,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct CgRect {
    at: CgPoint,
    w: f64,
    h: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGEventSourceCreate(state: i32) -> *const c_void;
    fn CGEventSourceSetLocalEventsSuppressionInterval(source: *const c_void, seconds: f64);
    fn CGEventCreate(source: *const c_void) -> *const c_void;
    fn CGEventCreateMouseEvent(source: *const c_void, kind: u32, at: CgPoint, button: u32) -> *const c_void;
    fn CGEventCreateKeyboardEvent(source: *const c_void, code: u16, down: bool) -> *const c_void;
    fn CGEventCreateScrollWheelEvent2(source: *const c_void, units: u32, wheels: u32, first: i32, second: i32, third: i32) -> *mut c_void;
    fn CGEventKeyboardSetUnicodeString(event: *const c_void, len: usize, text: *const u16);
    fn CGEventSetFlags(event: *const c_void, flags: u64);
    fn CGEventSetIntegerValueField(event: *const c_void, field: u32, value: i64);
    fn CGEventGetLocation(event: *const c_void) -> CgPoint;
    fn CGEventPost(tap: u32, event: *const c_void);
    fn CGDisplayBounds(display: u32) -> CgRect;
    fn CGMainDisplayID() -> u32;
}

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRelease(object: *const c_void);
}

#[link(name = "ApplicationServices", kind = "framework")]
unsafe extern "C" {
    static kAXTrustedCheckOptionPrompt: *const AnyObject;
    fn AXIsProcessTrusted() -> u8;
    fn AXIsProcessTrustedWithOptions(options: *const c_void) -> u8;
}

/// Whether NyX has the permission. It asks nobody.
pub fn allowed() -> bool {
    // SAFETY: it takes nothing.
    unsafe { AXIsProcessTrusted() != 0 }
}

/// Has macOS tell the person where to give it.
pub fn ask() {
    // SAFETY: the key is a string of the framework, and a dictionary of Foundation is
    // one of CoreFoundation.
    unsafe {
        let yes: Retained<AnyObject> = msg_send_id![class!(NSNumber), numberWithBool: Bool::YES];
        let options: Retained<AnyObject> = msg_send_id![class!(NSDictionary), dictionaryWithObject: &*yes, forKey: kAXTrustedCheckOptionPrompt];
        AXIsProcessTrustedWithOptions(Retained::as_ptr(&options).cast());
    }
}

/// Where the screen with this number of macOS's is on the desk.
pub fn screen(display: u32) -> Frame {
    // SAFETY: any number will do; that of no screen has no size.
    let CgRect { at, w, h } = unsafe { CGDisplayBounds(display) };
    Frame { x: at.x, y: at.y, w, h }
}

/// The number of the screen from whose corner all places are counted.
pub fn main_screen() -> u32 {
    // SAFETY: it takes nothing.
    unsafe { CGMainDisplayID() }
}

/// Where the pointer is.
pub fn pointer() -> Point {
    let Some(event) = Made::new(|| unsafe { CGEventCreate(null()) }) else { return (0.0, 0.0) };
    // SAFETY: an event of now has the place of the pointer.
    let CgPoint { x, y } = unsafe { CGEventGetLocation(event.0) };
    (x, y)
}

/// Something of CoreGraphics that is ours to release.
struct Made(*const c_void);

impl Made {
    fn new(make: impl FnOnce() -> *const c_void) -> Option<Self> {
        Some(make()).filter(|made| !made.is_null()).map(Self)
    }
}

impl Drop for Made {
    fn drop(&mut self) {
        // SAFETY: made by a call that gives it away, and released once.
        unsafe { CFRelease(self.0) }
    }
}

/// Two phones do not hold the mouse at the same time.
static HAND: Mutex<()> = Mutex::new(());

/// Takes these steps, for as long as `permit` holds: when it is taken back, what is
/// held down is let go and the rest is left.
pub fn take(steps: &[Step], permit: &Permit) -> Result<(), String> {
    let _hand = HAND.lock().unwrap_or_else(|broken| broken.into_inner());
    // Of no real keyboard: what the person at the Mac holds down is not in it.
    let source = Made::new(|| unsafe { CGEventSourceCreate(PRIVATE) }).ok_or("macOS lets NyX do nothing now")?;
    // SAFETY: a source of now. Their own mouse goes on meanwhile.
    unsafe { CGEventSourceSetLocalEventsSuppressionInterval(source.0, 0.0) };
    walk(steps, || permit.load(Ordering::SeqCst), |step| {
        if let Step::Rest(ms) = step {
            return std::thread::sleep(Duration::from_millis(*ms));
        }
        for event in events(step, &source) {
            // SAFETY: an event that was just made.
            unsafe { CGEventPost(HID, event.0) };
        }
    })
}

/// Gives each of `steps` to `does` while `may` says so, and then what lets go of all
/// that is still held down.
fn walk(steps: &[Step], may: impl Fn() -> bool, mut does: impl FnMut(&Step)) -> Result<(), String> {
    let mut held: Vec<Step> = Vec::new();
    let mut last = None;
    for step in steps {
        if !may() {
            for up in held.iter().rev() {
                // Where the pointer is by now, not where it went down.
                does(&match (up, last) {
                    (Step::Up { button, click, mods, .. }, Some(at)) => Step::Up { at, button: *button, click: *click, mods: *mods },
                    _ => up.clone(),
                });
            }
            return Err(STOPPED.into());
        }
        does(step);
        match step {
            Step::To { at, .. } => last = Some(*at),
            Step::Down { at, button, click, mods } => held.push(Step::Up { at: *at, button: *button, click: *click, mods: *mods }),
            Step::Key { stroke, down: true, .. } => held.push(Step::Key { stroke: *stroke, down: false, mods: LookMods::NONE }),
            Step::Up { .. } => held.retain(|up| !matches!(up, Step::Up { .. })),
            Step::Key { stroke, down: false, .. } => held.retain(|up| !matches!(up, Step::Key { stroke: of, .. } if of == stroke)),
            Step::Scroll { .. } | Step::Text(_) | Step::Rest(_) => {}
        }
    }
    Ok(())
}

/// The flags of what is held down.
fn flags(mods: LookMods) -> u64 {
    let all = [(mods.shift, 0x2_0002), (mods.ctrl, 0x4_0001), (mods.opt, 0x8_0020), (mods.cmd, 0x10_0008)];
    all.into_iter().filter(|(down, _)| *down).map(|(_, flag)| flag).sum()
}

/// The kinds of a button's events (down, up, dragged), and its number.
fn of(button: LookButton) -> ([u32; 3], u32) {
    match button {
        LookButton::Left => ([1, 2, 6], 0),
        LookButton::Right => ([3, 4, 7], 1),
        LookButton::Middle => ([25, 26, 27], 2),
    }
}

/// The events of a step.
fn events(step: &Step, source: &Made) -> Vec<Made> {
    // SAFETY: documented calls with a source and events that live as long as they are
    // used; a text is as long as is said.
    let mouse = |kind, (x, y): Point, button, click, mods| {
        let event = Made::new(|| unsafe { CGEventCreateMouseEvent(source.0, kind, CgPoint { x, y }, button) })?;
        unsafe {
            CGEventSetIntegerValueField(event.0, CLICKS, click);
            CGEventSetIntegerValueField(event.0, BUTTON, button.into());
            CGEventSetFlags(event.0, flags(mods));
        }
        Some(event)
    };
    let key = |Stroke { code, flags: own }: Stroke, down, mods| {
        let event = Made::new(|| unsafe { CGEventCreateKeyboardEvent(source.0, code, down) })?;
        unsafe { CGEventSetFlags(event.0, own | flags(mods)) };
        Some(event)
    };
    let made = match step {
        Step::To { at, holds: None, mods } => vec![mouse(MOVED, *at, 0, 0, *mods)],
        Step::To { at, holds: Some(button), mods } => vec![mouse(of(*button).0[2], *at, of(*button).1, 1, *mods)],
        Step::Down { at, button, click, mods } => vec![mouse(of(*button).0[0], *at, of(*button).1, (*click).into(), *mods)],
        Step::Up { at, button, click, mods } => vec![mouse(of(*button).0[1], *at, of(*button).1, (*click).into(), *mods)],
        // A wheel says how far what is seen goes down: the other way round.
        Step::Scroll { dx, dy } => vec![Made::new(|| unsafe { CGEventCreateScrollWheelEvent2(source.0, PIXELS, 2, -dy, -dx, 0) })],
        Step::Key { stroke, down, mods } => vec![key(*stroke, *down, *mods)],
        Step::Text(text) => {
            let units: Vec<u16> = text.encode_utf16().collect();
            let piece = |down| {
                let event = key(Stroke { code: 0, flags: 0 }, down, LookMods::NONE)?;
                unsafe { CGEventKeyboardSetUnicodeString(event.0, units.len(), units.as_ptr()) };
                Some(event)
            };
            vec![piece(true), piece(false)]
        }
        Step::Rest(_) => Vec::new(),
    };
    made.into_iter().flatten().collect()
}

#[cfg(test)]
mod tests {
    use super::super::keys::Keyboard;
    use super::super::steps;
    use super::*;
    use nyx_remote::{LookAct, LookKey, LookPlace};

    #[link(name = "CoreGraphics", kind = "framework")]
    unsafe extern "C" {
        fn CGEventGetType(event: *const c_void) -> u32;
        fn CGEventGetFlags(event: *const c_void) -> u64;
        fn CGEventGetIntegerValueField(event: *const c_void, field: u32) -> i64;
        fn CGEventKeyboardGetUnicodeString(event: *const c_void, room: usize, len: *mut usize, text: *mut u16);
    }

    const CODE: u32 = 9;

    /// The events are made and looked at, and none is sent anywhere.
    fn made(step: Step) -> Vec<(u32, Point, u64, Made)> {
        let source = Made::new(|| unsafe { CGEventSourceCreate(PRIVATE) }).unwrap();
        let look = |event: Made| {
            let (at, kind, flags) = unsafe { (CGEventGetLocation(event.0), CGEventGetType(event.0), CGEventGetFlags(event.0)) };
            (kind, (at.x, at.y), flags & 0xff_0000, event)
        };
        events(&step, &source).into_iter().map(look).collect()
    }

    fn field(event: &Made, field: u32) -> i64 {
        unsafe { CGEventGetIntegerValueField(event.0, field) }
    }

    #[test]
    fn a_step_is_the_event_that_it_should_be() {
        let mods = LookMods { cmd: true, shift: true, ..LookMods::NONE };
        let down = made(Step::Down { at: (-40.0, 12.5), button: LookButton::Right, click: 2, mods });
        let (kind, at, flags, event) = &down[0];
        assert_eq!((*kind, *at, *flags), (3, (-40.0, 12.5), 0x12_0000));
        assert_eq!((field(event, CLICKS), field(event, BUTTON)), (2, 1));
        assert_eq!(made(Step::Up { at: (1.0, 1.0), button: LookButton::Middle, click: 1, mods: LookMods::NONE })[0].0, 26);
        assert_eq!(made(Step::To { at: (1.0, 1.0), holds: None, mods: LookMods::NONE })[0].0, MOVED);
        assert_eq!(made(Step::To { at: (1.0, 1.0), holds: Some(LookButton::Left), mods: LookMods::NONE })[0].0, 6);
        let up = made(Step::Key { stroke: Stroke { code: 123, flags: 0xa0_0000 }, down: false, mods: LookMods { ctrl: true, ..LookMods::NONE } });
        assert_eq!((up[0].0, up[0].2, field(&up[0].3, CODE)), (11, 0xa4_0000, 123));
        // A modifier is said as macOS says one.
        assert_eq!(made(Step::Key { stroke: Stroke { code: 55, flags: 0 }, down: true, mods: LookMods { cmd: true, ..LookMods::NONE } })[0].0, 12);
        // These two are how far each wheel went, in points.
        let wheel = made(Step::Scroll { dx: 30, dy: 400 });
        assert_eq!((wheel[0].0, field(&wheel[0].3, 96), field(&wheel[0].3, 97)), (22, -400, -30));
        assert!(made(Step::Rest(5)).is_empty());
    }

    #[test]
    fn a_text_is_in_its_events_whatever_the_keyboard() {
        let events = made(Step::Text("Xin chào 👋🏽".into()));
        assert_eq!(events.iter().map(|event| event.0).collect::<Vec<_>>(), [10, 11]);
        for (.., event) in &events {
            let (mut len, mut text) = (0, [0u16; 40]);
            unsafe { CGEventKeyboardGetUnicodeString(event.0, text.len(), &mut len, text.as_mut_ptr()) };
            assert_eq!(String::from_utf16_lossy(&text[..len]), "Xin chào 👋🏽");
        }
    }

    #[test]
    fn what_is_held_down_is_let_go_when_it_is_stopped() {
        let frame = Frame { x: 0.0, y: 0.0, w: 100.0, h: 100.0 };
        let all = |act: &LookAct| steps(act, frame, (0.0, 0.0), &Keyboard::default()).unwrap();
        let stop_after = |steps: &[Step], n: usize| {
            let (count, mut seen) = (std::cell::Cell::new(0), Vec::new());
            let outcome = walk(steps, || count.get() < n, |step| {
                count.set(count.get() + 1);
                seen.push(step.clone());
            });
            (outcome, seen)
        };
        let drag = all(&LookAct::Drag { from: LookPlace { x: 0.0, y: 0.0 }, to: LookPlace { x: 0.8, y: 0.8 }, ms: 0 });
        let (outcome, seen) = stop_after(&drag, 7);
        assert_eq!(outcome, Err(STOPPED.into()));
        let Some(Step::To { at, .. }) = seen.iter().rev().find(|step| matches!(step, Step::To { .. })) else { panic!() };
        assert_eq!(seen.last(), Some(&Step::Up { at: *at, button: LookButton::Left, click: 1, mods: LookMods::NONE }));
        assert_eq!(seen.len(), 8);
        let switch = all(&LookAct::Key(LookKey::Tab, LookMods { cmd: true, ctrl: true, ..LookMods::NONE }));
        let (_, seen) = stop_after(&switch, 3);
        let up: Vec<u16> = seen[3..].iter().map(|step| if let Step::Key { stroke, down: false, .. } = step { stroke.code } else { 0 }).collect();
        assert_eq!(up, [48, 55, 59], "the key, ⌘ and ⌃");
        let (outcome, seen) = stop_after(&drag, usize::MAX);
        assert_eq!((outcome, seen), (Ok(()), drag), "nothing more once it is done");
        assert_eq!(stop_after(&switch, 0), (Err(STOPPED.into()), Vec::new()));
    }

    #[test]
    fn a_screen_has_a_place_and_so_has_the_pointer() {
        let main = screen(main_screen());
        assert!((main.x, main.y) == (0.0, 0.0) && main.w > 0.0 && main.h > 0.0, "{main:?}");
        assert_eq!(screen(0xffff_fff0).w, 0.0);
        let (x, y) = pointer();
        assert!(x.is_finite() && y.is_finite());
    }
}
