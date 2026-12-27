//! A picture of a whole screen, which macOS takes with ScreenCaptureKit once the
//! person let NyX do that. Not for the main thread: it waits for macOS.

use std::ffi::c_void;
use std::path::Path;
use std::sync::mpsc::{self, SyncSender};
use std::time::Duration;

use block2::{Block, RcBlock};
use objc2::encode::{Encode, Encoding};
use objc2::rc::{Allocated, Retained, autoreleasepool};
use objc2::runtime::{AnyClass, AnyObject, Bool};
use objc2::{msg_send, msg_send_id};

use crate::picture::Image;

/// What the phone shows then: where the person allows it on the Mac.
pub const NOT_ALLOWED: &str = "NyX needs Screen Recording permission on this Mac: System Settings › Privacy & Security › Screen & System Audio Recording";
const TOO_OLD: &str = "pictures of a whole screen need macOS 14 on this Mac";
const GONE: &str = "this screen is not connected any more";
const NOTHING: &str = "macOS gave no picture of this screen";

/// How long macOS may take for each of its two answers.
const WAIT: Duration = Duration::from_secs(5);

/// Whether NyX may. macOS is asked to ask the person once and never again, which
/// the file `asked` says: a phone that looks every other second would have them
/// asked as often.
pub fn allowed(asked: Option<&Path>) -> Result<(), String> {
    // SAFETY: neither takes anything, and any thread may call them.
    unsafe {
        if CGPreflightScreenCaptureAccess() {
            return Ok(());
        }
        if asked.is_some_and(|file| std::fs::File::create_new(file).is_ok()) {
            CGRequestScreenCaptureAccess();
        }
    }
    Err(NOT_ALLOWED.into())
}

/// The screen with this number of macOS's, `width` by `height` pixels large.
pub fn take(display: u32, width: u32, height: u32) -> Result<Image, String> {
    autoreleasepool(|_| {
        let kit = Kit::load().ok_or(TOO_OLD)?;
        // SAFETY: ScreenCaptureKit's messages, with the types it declares. It
        // copies the blocks and calls each once, on a thread of its own.
        unsafe {
            let (send, content) = mpsc::sync_channel(1);
            let got = answer(send);
            let _: () = msg_send![kit.content, getShareableContentWithCompletionHandler: &*got];
            let content = content.recv_timeout(WAIT).map_err(|_| NOTHING)?.ok_or(NOTHING)?.0;
            let displays: Retained<AnyObject> = msg_send_id![&content, displays];
            let count: usize = msg_send![&displays, count];
            let is = |at: usize| {
                let one: Retained<AnyObject> = msg_send_id![&displays, objectAtIndex: at];
                let id: u32 = msg_send![&one, displayID];
                (id == display).then_some(one)
            };
            let screen = (0..count).find_map(is).ok_or(GONE)?;
            let none: Retained<AnyObject> = msg_send_id![objc2::class!(NSArray), array];
            let alloc: Allocated<AnyObject> = msg_send_id![kit.filter, alloc];
            let filter: Retained<AnyObject> = msg_send_id![alloc, initWithDisplay: &*screen, excludingWindows: &*none];
            let how: Retained<AnyObject> = msg_send_id![kit.how, new];
            let _: () = msg_send![&how, setWidth: width as usize];
            let _: () = msg_send![&how, setHeight: height as usize];
            let _: () = msg_send![&how, setShowsCursor: Bool::YES];
            let (send, picture) = mpsc::sync_channel(1);
            let done = RcBlock::new(move |image: Cg, _error: *mut AnyObject| {
                let _ = send.try_send(Image::hold(image.0));
            });
            let done: &Block<dyn Fn(Cg, *mut AnyObject)> = &done;
            let _: () = msg_send![kit.shots, captureImageWithFilter: &*filter, configuration: &*how, completionHandler: done];
            picture.recv_timeout(WAIT).ok().flatten().ok_or(NOTHING.into())
        }
    })
}

/// A CGImage, or null.
#[repr(transparent)]
struct Cg(*const c_void);

// SAFETY: a pointer to CoreGraphics' own struct, as the block declares it.
unsafe impl Encode for Cg {
    const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
}

/// An object that a block hands to the thread that waits for it.
struct Handed(Retained<AnyObject>);

// SAFETY: what macOS says of its screens and windows, which nobody changes; the
// thread that gave it is done with it.
unsafe impl Send for Handed {}

fn answer(send: SyncSender<Option<Handed>>) -> RcBlock<dyn Fn(*mut AnyObject, *mut AnyObject)> {
    RcBlock::new(move |object: *mut AnyObject, _error: *mut AnyObject| {
        // SAFETY: an object or nil, alive during the call.
        let _ = send.try_send(unsafe { Retained::retain(object) }.map(Handed));
    })
}

/// The classes for it.
struct Kit {
    content: &'static AnyClass,
    filter: &'static AnyClass,
    how: &'static AnyClass,
    shots: &'static AnyClass,
}

impl Kit {
    /// Loads the framework when it is first needed: NyX starts without it.
    fn load() -> Option<Self> {
        // SAFETY: the path of a framework of macOS, which stays loaded.
        unsafe { libc::dlopen(c"/System/Library/Frameworks/ScreenCaptureKit.framework/ScreenCaptureKit".as_ptr(), libc::RTLD_LAZY) };
        Some(Self {
            content: AnyClass::get("SCShareableContent")?,
            filter: AnyClass::get("SCContentFilter")?,
            how: AnyClass::get("SCStreamConfiguration")?,
            // From macOS 14 on.
            shots: AnyClass::get("SCScreenshotManager")?,
        })
    }
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
    #[cfg(test)]
    fn CGMainDisplayID() -> u32;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Only where the terminal that runs it may record the screen: it never asks.
    #[test]
    #[ignore = "takes a picture of the screen"]
    fn a_screen_is_as_large_as_was_asked_for() {
        assert_eq!(allowed(None), Ok(()), "this terminal may not record the screen");
        let began = std::time::Instant::now();
        let image = take(unsafe { CGMainDisplayID() }, 1200, 750).unwrap();
        assert_eq!((image.width(), image.height()), (1200, 750));
        let jpeg = crate::picture::jpeg(&image, 1200).unwrap();
        println!("{} bytes in {:?}", jpeg.data.len(), began.elapsed());
        assert_eq!(take(0xffff_fff0, 100, 100).err(), Some(GONE.into()));
    }
}
