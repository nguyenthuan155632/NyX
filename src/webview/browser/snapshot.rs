//! Pictures of a page as WebKit makes them. The main thread only takes hold of
//! one: its pixels are read, and a file is made of it, on other threads.

use super::*;

/// What a picture that cannot be had is told as.
pub const NO_PICTURE: &str = "no picture could be taken of the page";

/// A picture of what is in view, as the engine of the page made it. Each way to
/// read it takes a moment: not on the main thread.
#[derive(Clone, Debug, PartialEq)]
pub enum Taken {
    /// WebKit's, of which nothing is made yet.
    Snapshot(Snapshot),
    /// Chrome's, a PNG file.
    Png(Arc<Vec<u8>>),
}

impl Taken {
    pub fn image(&self) -> Result<Image, String> {
        let mut image = Image::default();
        let png = match self {
            Taken::Snapshot(snapshot) if snapshot.pixels().is_some_and(|pixels| pixels.read(&mut image, 1)) => return Ok(image),
            // Of another kind than WebKit makes so far.
            Taken::Snapshot(_) => &self.file().ok_or(NO_PICTURE)?,
            Taken::Png(png) => png,
        };
        image.decode(png).map_err(|e| e.to_string())?;
        Ok(image)
    }

    /// It for `crate::picture`, which makes a smaller one of it.
    pub fn drawn(&self) -> Option<crate::picture::Image> {
        match self {
            // SAFETY: a CGImage, held meanwhile.
            Taken::Snapshot(snapshot) => unsafe { crate::picture::Image::hold(snapshot.cg()) },
            Taken::Png(png) => crate::picture::Image::read(png),
        }
    }

    /// The whole of it as a PNG file.
    pub fn file(&self) -> Option<Arc<Vec<u8>>> {
        match self {
            Taken::Snapshot(snapshot) => snapshot.png().map(Arc::new),
            Taken::Png(png) => Some(png.clone()),
        }
    }
}

/// A CGImage, which only its owner lets go of.
#[repr(transparent)]
pub(super) struct CgImage(pub(super) *mut c_void);

// SAFETY: a pointer to CoreGraphics' own struct, as the methods declare it.
unsafe impl Encode for CgImage {
    const ENCODING: Encoding = Encoding::Pointer(&Encoding::Struct("CGImage", &[]));
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGImageGetWidth(image: *mut c_void) -> usize;
    fn CGImageGetHeight(image: *mut c_void) -> usize;
    fn CGImageGetBytesPerRow(image: *mut c_void) -> usize;
    fn CGImageGetBitsPerPixel(image: *mut c_void) -> usize;
    fn CGImageGetBitmapInfo(image: *mut c_void) -> u32;
    fn CGImageGetDataProvider(image: *mut c_void) -> *mut c_void;
    fn CGDataProviderCopyData(provider: *mut c_void) -> *mut AnyObject;
}

/// What WebKit drew, in the memory it drew it in: holding it copies nothing.
#[derive(Clone)]
pub struct Snapshot {
    /// A CGImage, which is an object like any other to hold and to let go of.
    image: Retained<AnyObject>,
    /// In points.
    size: (f64, f64),
}

// SAFETY: a CGImage never changes, and CoreGraphics lets any thread read it and
// let go of it. WebKit draws each into memory of its own, which it is done with
// once it hands it over, and counts who holds that in a way safe for threads.
unsafe impl Send for Snapshot {}

impl PartialEq for Snapshot {
    /// The same one, not one that looks the same.
    fn eq(&self, other: &Snapshot) -> bool {
        std::ptr::eq(&*self.image, &*other.image)
    }
}

impl std::fmt::Debug for Snapshot {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Snapshot({}x{} pt)", self.size.0, self.size.1)
    }
}

impl Snapshot {
    /// Takes hold of what `image`, an NSImage, shows.
    pub(super) unsafe fn of(image: &AnyObject) -> Option<Snapshot> {
        // SAFETY: the caller passes an NSImage. Its CGImage lives as long as
        // it, and is retained here to live on.
        unsafe {
            let none = std::ptr::null::<AnyObject>();
            let CgImage(cg) = msg_send![image, CGImageForProposedRect: std::ptr::null_mut::<Frame>(), context: none, hints: none];
            let Size { w, h } = msg_send![image, size];
            Some(Snapshot { image: Retained::retain(cg.cast())?, size: (w, h) })
        }
    }

    fn cg(&self) -> *mut c_void {
        Retained::as_ptr(&self.image).cast_mut().cast()
    }

    /// Its pixels where they are; `None` when they are not laid out as WebKit
    /// does: blue, green, red and how much covers.
    pub(super) fn pixels(&self) -> Option<Pixels> {
        const LITTLE_ENDIAN: u32 = 2 << 12;
        const ALPHA_FIRST: [u32; 3] = [2, 4, 6];
        let cg = self.cg();
        // SAFETY: a CGImage that is held meanwhile, as is its provider by it;
        // the data is this function's to release, and an NSData.
        unsafe {
            let info = CGImageGetBitmapInfo(cg);
            if CGImageGetBitsPerPixel(cg) != 32 || info & 0x7000 != LITTLE_ENDIAN || !ALPHA_FIRST.contains(&(info & 0x1f)) {
                return None;
            }
            let provider = CGImageGetDataProvider(cg);
            if provider.is_null() {
                return None;
            }
            let data = Retained::from_raw(CGDataProviderCopyData(provider))?;
            Some(Pixels { width: CGImageGetWidth(cg), height: CGImageGetHeight(cg), across: CGImageGetBytesPerRow(cg), data })
        }
    }

    /// The PNG file AppKit makes of it: every dot as it is, with its colour
    /// profile, and how many go to a point.
    fn png(&self) -> Option<Vec<u8>> {
        // SAFETY: AppKit's messages with the types it declares, to an
        // NSBitmapImageRep that no other thread knows of; each step may answer
        // nil. The bytes are copied while the NSData that has them is held.
        autoreleasepool(|_| unsafe {
            let alloc: Allocated<AnyObject> = msg_send_id![class!(NSBitmapImageRep), alloc];
            let rep: Option<Retained<AnyObject>> = msg_send_id![alloc, initWithCGImage: CgImage(self.cg())];
            let rep = rep?;
            let _: () = msg_send![&rep, setSize: Size { w: self.size.0, h: self.size.1 }];
            let none: Retained<AnyObject> = msg_send_id![class!(NSDictionary), dictionary];
            let data: Option<Retained<AnyObject>> = msg_send_id![&rep, representationUsingType: PNG, properties: &*none];
            data_bytes(&*data?)
        })
    }
}

/// The pixels of a snapshot, not copied either.
pub(super) struct Pixels {
    width: usize,
    height: usize,
    across: usize,
    /// An NSData.
    data: Retained<AnyObject>,
}

impl PartialEq for Pixels {
    fn eq(&self, other: &Pixels) -> bool {
        (self.width, self.height, self.across) == (other.width, other.height, other.across) && self.bytes() == other.bytes()
    }
}

impl Pixels {
    fn bytes(&self) -> &[u8] {
        // SAFETY: an NSData that nobody changes (see `Snapshot`), and that is
        // held as long as the slice is.
        unsafe {
            let len: usize = msg_send![&self.data, length];
            let bytes: *const c_void = msg_send![&self.data, bytes];
            if bytes.is_null() { &[] } else { std::slice::from_raw_parts(bytes.cast(), len) }
        }
    }

    pub(super) fn size(&self) -> (u32, u32) {
        (self.width as u32, self.height as u32)
    }

    /// Makes `image` of them, with `by` of them along each side for one.
    pub(super) fn read(&self, image: &mut Image, by: u32) -> bool {
        image.read_bgra(self.bytes(), self.size(), self.across, by)
    }
}

/// Takes a picture of what `view` shows, for `done`: with every dot, or one for
/// `by` along each side, which WebKit is done with sooner. It draws the page
/// anew at that size, so such a picture is like no other but one of the same
/// size, and it has what is selected marked, which one with every dot has not.
pub(super) unsafe fn snapshot(view: &AnyObject, by: u32, done: impl Fn(Option<Snapshot>) + 'static) {
    // SAFETY: WebKit passes an NSImage or nil, alive during the call, on the
    // main thread.
    let done = RcBlock::new(move |image: *mut AnyObject, _error: *mut AnyObject| done(unsafe { image.as_ref().and_then(|image| Snapshot::of(image)) }));
    // SAFETY: the caller passes a web view, on the main thread; a nil
    // configuration, or one that only has a width in points, takes what is
    // visible. WebKit copies the block, whose two arguments are objects.
    unsafe {
        let small: Option<Retained<AnyObject>> = (by > 1).then(|| {
            let small: Retained<AnyObject> = msg_send_id![class!(WKSnapshotConfiguration), new];
            let bounds: Frame = msg_send![view, bounds];
            let width: Retained<AnyObject> = msg_send_id![class!(NSNumber), numberWithDouble: bounds.w / f64::from(by)];
            let _: () = msg_send![&small, setSnapshotWidth: &*width];
            small
        });
        let small = small.as_ref().map_or(std::ptr::null(), Retained::as_ptr);
        let _: () = msg_send![view, takeSnapshotWithConfiguration: small, completionHandler: &*done];
    }
}

/// Hands `done` a picture of what the preview `view` shows.
pub(in crate::webview) unsafe fn of_preview(view: &AnyObject, done: impl Fn(Option<Taken>) + 'static) {
    // SAFETY: as the caller says: a web view, on the main thread.
    unsafe { snapshot(view, 1, move |taken| done(taken.map(Taken::Snapshot))) }
}

/// Takes one look at the web view at this address for the wait `tag`, which
/// gets nothing at all once it is over. `by`: see [`snapshot`].
pub(super) fn look(view: usize, tag: u64, by: u32, tx: mpsc::Sender<Option<Snapshot>>) {
    if entry(view as *const AnyObject, |e| e.watched) != Some(Some(tag)) {
        return;
    }
    // SAFETY: on the main thread; a web view with an entry is alive.
    unsafe {
        snapshot(&*(view as *const AnyObject), by, move |taken| drop(tx.send(taken)));
    }
}
