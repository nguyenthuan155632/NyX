//! A picture made as small as a phone wants it. macOS reads and writes the
//! files, so whatever it knows can be sent, also what a phone could not show.

mod canvas;
mod pixels;

use std::ffi::{c_char, c_void};
use std::ptr;
use std::sync::{Condvar, Mutex, PoisonError};
use std::time::Duration;

use nyx_remote::limits::MAX_PICTURE;
use nyx_remote::{Mime, Picture};

pub use canvas::{jpeg, small, together};
pub use pixels::pixels;

/// A file up to this size is sent as it is when its picture is small enough, and
/// one with holes in it stays a PNG.
const LIGHT: usize = 512 * 1024;
/// More pixels than this are not read: a small file can have any number. Nor are more
/// of them at the same time, for however many phones, as each takes four bytes of memory.
const MOST_PIXELS: u64 = 200_000_000;
/// How long one waits for others that are read.
const WAITS: Duration = Duration::from_secs(20);
const TOO_MANY: &str = "NyX has several large pictures to read just now: try again";

/// The pixels of the pictures that are read now.
static READ_NOW: Room = Room::new(MOST_PIXELS);

struct Room {
    most: u64,
    used: Mutex<u64>,
    freed: Condvar,
}

/// A place for one picture, until this is dropped.
struct Inside<'a>(&'a Room, u64);

impl Room {
    const fn new(most: u64) -> Self {
        Self { most, used: Mutex::new(0), freed: Condvar::new() }
    }

    /// Waits until there is room for `pixels` more. One that is larger than all of it
    /// goes in alone. `None` when that takes longer than `limit`.
    fn enter(&self, pixels: u64, limit: Duration) -> Option<Inside<'_>> {
        let used = self.used.lock().unwrap_or_else(PoisonError::into_inner);
        let full = |used: &mut u64| *used > 0 && *used + pixels > self.most;
        let (mut used, waited) = self.freed.wait_timeout_while(used, limit, full).unwrap_or_else(PoisonError::into_inner);
        (!waited.timed_out()).then(|| {
            *used += pixels;
            Inside(self, pixels)
        })
    }
}

impl Drop for Inside<'_> {
    fn drop(&mut self) {
        *self.0.used.lock().unwrap_or_else(PoisonError::into_inner) -= self.1;
        self.0.freed.notify_all();
    }
}

/// The picture in the file `bytes`, with at most `max` pixels on its longest side.
/// It is never made larger.
pub fn scaled(bytes: &[u8], max: u32) -> Result<Picture, String> {
    let cannot = || "this picture cannot be read".to_string();
    let source = Source::open(bytes).ok_or_else(cannot)?;
    let (width, height) = source.size().ok_or_else(cannot)?;
    if u64::from(width) * u64::from(height) > MOST_PIXELS {
        return Err(format!("this picture is too large to send: {width} × {height} pixels"));
    }
    // Until it is written again: what is read of it may be as large.
    let _inside = READ_NOW.enter(u64::from(width) * u64::from(height), WAITS).ok_or(TOO_MANY)?;
    let image = source.image(max.clamp(1, width.max(height))).ok_or_else(cannot)?;
    let sent = |mime, data| Picture { mime, data, width: image.width(), height: image.height() };
    if width.max(height) <= max && bytes.len() <= LIGHT && let Some(mime) = shown(bytes) {
        return Ok(sent(mime, bytes.to_vec()));
    }
    if image.has_holes() && let Some(data) = image.file("public.png", 1.0).filter(|data| data.len() <= LIGHT) {
        return Ok(sent(Mime::Png, data));
    }
    let small = [0.8, 0.5].into_iter().filter_map(|quality| image.file("public.jpeg", quality)).find(|data| data.len() <= MAX_PICTURE);
    small.map(|data| sent(Mime::Jpeg, data)).ok_or_else(|| "this picture is too large to send".into())
}

/// What `bytes` are, when a phone can show it.
fn shown(bytes: &[u8]) -> Option<Mime> {
    match bytes {
        [0x89, b'P', b'N', b'G', ..] => Some(Mime::Png),
        [0xff, 0xd8, 0xff, ..] => Some(Mime::Jpeg),
        [b'G', b'I', b'F', b'8', ..] => Some(Mime::Gif),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => Some(Mime::Webp),
        _ => None,
    }
}

type Ref = *const c_void;

/// Something of Core Foundation that is let go with this.
struct Held(Ref);

impl Held {
    /// `made` is of a function that creates or copies, or null.
    fn new(made: Ref) -> Option<Self> {
        (!made.is_null()).then(|| Self(made))
    }
}

impl Drop for Held {
    fn drop(&mut self) {
        // SAFETY: it is not null, and this owns one count of it.
        unsafe { CFRelease(self.0) }
    }
}

fn number(value: f64) -> Option<Held> {
    // SAFETY: the pointer is to a double, as the type says, which is copied.
    Held::new(unsafe { CFNumberCreate(ptr::null(), DOUBLE, (&raw const value).cast()) })
}

fn dictionary(pairs: &[(Ref, Ref)]) -> Option<Held> {
    let (keys, values): (Vec<Ref>, Vec<Ref>) = pairs.iter().copied().unzip();
    // SAFETY: both have as many entries as is said, all of Core Foundation; the
    // dictionary holds them itself.
    Held::new(unsafe { CFDictionaryCreate(ptr::null(), keys.as_ptr(), values.as_ptr(), pairs.len() as isize, &raw const kCFTypeDictionaryKeyCallBacks, &raw const kCFTypeDictionaryValueCallBacks) })
}

struct Source(Held);

impl Source {
    fn open(bytes: &[u8]) -> Option<Self> {
        // SAFETY: the bytes are copied, and the source holds the copy.
        unsafe {
            let data = Held::new(CFDataCreate(ptr::null(), bytes.as_ptr(), bytes.len() as isize))?;
            Held::new(CGImageSourceCreateWithData(data.0, ptr::null())).map(Self)
        }
    }

    /// The width and the height as the file has them, unturned.
    fn size(&self) -> Option<(u32, u32)> {
        // SAFETY: the values belong to the dictionary, which outlives their use,
        // and a value that is no number is not taken for one.
        unsafe {
            let known = Held::new(CGImageSourceCopyPropertiesAtIndex(self.0.0, 0, ptr::null()))?;
            let side = |key: Ref| {
                let value = CFDictionaryGetValue(known.0, key);
                let mut side = 0f64;
                let read = !value.is_null() && CFGetTypeID(value) == CFNumberGetTypeID() && CFNumberGetValue(value, DOUBLE, (&raw mut side).cast()) != 0;
                (read && side >= 1.0).then_some(side as u32)
            };
            Some((side(kCGImagePropertyPixelWidth)?, side(kCGImagePropertyPixelHeight)?))
        }
    }

    /// The first picture in it, turned as it is meant to be.
    fn image(&self, max: u32) -> Option<Image> {
        let max = number(max.into())?;
        // SAFETY: the keys and `kCFBooleanTrue` are constants of the frameworks.
        unsafe {
            let yes = kCFBooleanTrue;
            let wish = dictionary(&[(kCGImageSourceCreateThumbnailFromImageAlways, yes), (kCGImageSourceCreateThumbnailWithTransform, yes), (kCGImageSourceThumbnailMaxPixelSize, max.0)])?;
            Held::new(CGImageSourceCreateThumbnailAtIndex(self.0.0, 0, wish.0)).map(Image)
        }
    }
}

/// A CGImage.
pub struct Image(Held);

// SAFETY: a CGImage never changes, and any thread may read it or let go of it.
unsafe impl Send for Image {}

impl Image {
    pub fn width(&self) -> u32 {
        // SAFETY: it is an image, as with the two after it.
        unsafe { CGImageGetWidth(self.0.0.cast_mut()) as u32 }
    }

    pub fn height(&self) -> u32 {
        unsafe { CGImageGetHeight(self.0.0.cast_mut()) as u32 }
    }

    /// Whether one can see through it, or could.
    fn has_holes(&self) -> bool {
        // None, and the two where the fourth byte says nothing.
        !matches!(unsafe { CGImageGetAlphaInfo(self.0.0) }, 0 | 5 | 6)
    }

    /// It as a file of the type `kind`. What one can see through is white in a
    /// JPEG.
    fn file(&self, kind: &str, quality: f64) -> Option<Vec<u8>> {
        let quality = number(quality)?;
        // SAFETY: everything handed over is held until the file is finished, and
        // the bytes are copied out of the data before that is let go.
        unsafe {
            let data = Held::new(CFDataCreateMutable(ptr::null(), 0))?;
            let kind = Held::new(CFStringCreateWithBytes(ptr::null(), kind.as_ptr(), kind.len() as isize, UTF8, 0))?;
            let file = Held::new(CGImageDestinationCreateWithData(data.0, kind.0, 1, ptr::null()))?;
            let white = Held::new(CGColorCreateSRGB(1.0, 1.0, 1.0, 1.0))?;
            let how = dictionary(&[(kCGImageDestinationLossyCompressionQuality, quality.0), (kCGImageDestinationBackgroundColor, white.0)])?;
            CGImageDestinationAddImage(file.0, self.0.0, how.0);
            if !CGImageDestinationFinalize(file.0) {
                return None;
            }
            let (start, len) = (CFDataGetBytePtr(data.0), CFDataGetLength(data.0) as usize);
            (!start.is_null()).then(|| std::slice::from_raw_parts(start, len).to_vec())
        }
    }
}

/// `kCFNumberDoubleType`.
const DOUBLE: isize = 13;
/// `kCFStringEncodingUTF8`.
const UTF8: u32 = 0x0800_0100;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    static kCFBooleanTrue: Ref;
    // Tables of functions, of which only the place is used.
    static kCFTypeDictionaryKeyCallBacks: c_char;
    static kCFTypeDictionaryValueCallBacks: c_char;
    fn CFRelease(of: Ref);
    fn CFGetTypeID(of: Ref) -> usize;
    fn CFNumberGetTypeID() -> usize;
    fn CFNumberCreate(allocator: Ref, kind: isize, value: *const c_void) -> Ref;
    fn CFNumberGetValue(number: Ref, kind: isize, value: *mut c_void) -> u8;
    fn CFDictionaryCreate(allocator: Ref, keys: *const Ref, values: *const Ref, count: isize, of_keys: *const c_char, of_values: *const c_char) -> Ref;
    fn CFDictionaryGetValue(dictionary: Ref, key: Ref) -> Ref;
    fn CFStringCreateWithBytes(allocator: Ref, bytes: *const u8, len: isize, encoding: u32, external: u8) -> Ref;
    fn CFDataCreate(allocator: Ref, bytes: *const u8, len: isize) -> Ref;
    fn CFDataCreateMutable(allocator: Ref, capacity: isize) -> Ref;
    fn CFDataGetBytePtr(data: Ref) -> *const u8;
    fn CFDataGetLength(data: Ref) -> isize;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGImageGetWidth(image: *mut c_void) -> usize;
    fn CGImageGetHeight(image: *mut c_void) -> usize;
    fn CGImageGetAlphaInfo(image: Ref) -> u32;
    fn CGColorCreateSRGB(red: f64, green: f64, blue: f64, alpha: f64) -> Ref;
}

#[link(name = "ImageIO", kind = "framework")]
unsafe extern "C" {
    static kCGImagePropertyPixelWidth: Ref;
    static kCGImagePropertyPixelHeight: Ref;
    static kCGImageSourceCreateThumbnailFromImageAlways: Ref;
    static kCGImageSourceCreateThumbnailWithTransform: Ref;
    static kCGImageSourceThumbnailMaxPixelSize: Ref;
    static kCGImageDestinationLossyCompressionQuality: Ref;
    static kCGImageDestinationBackgroundColor: Ref;
    fn CGImageSourceCreateWithData(data: Ref, options: Ref) -> Ref;
    fn CGImageSourceCopyPropertiesAtIndex(source: Ref, at: usize, options: Ref) -> Ref;
    fn CGImageSourceCreateThumbnailAtIndex(source: Ref, at: usize, options: Ref) -> Ref;
    fn CGImageDestinationCreateWithData(data: Ref, kind: Ref, count: usize, options: Ref) -> Ref;
    fn CGImageDestinationAddImage(file: Ref, image: Ref, options: Ref);
    fn CGImageDestinationFinalize(file: Ref) -> bool;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A PNG in which no pixel is like the one beside it.
    pub(super) fn png(width: u32, height: u32, color: png::ColorType) -> Vec<u8> {
        let (mut bytes, mut seed) = (Vec::new(), 7u32);
        let mut file = png::Encoder::new(&mut bytes, width, height);
        file.set_color(color);
        let each = if color == png::ColorType::Rgba { 4 } else { 3 };
        let noise: Vec<u8> = (0..width * height * each)
            .map(|_| {
                seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
                (seed >> 24) as u8
            })
            .collect();
        file.write_header().unwrap().write_image_data(&noise).unwrap();
        bytes
    }

    #[test]
    fn only_so_many_pixels_are_read_at_once() {
        let (room, short) = (Room::new(100), Duration::from_millis(20));
        let (one, two) = (room.enter(60, short).unwrap(), room.enter(40, short).unwrap());
        assert!(room.enter(1, short).is_none());
        std::thread::scope(|scope| {
            let waits = scope.spawn(|| room.enter(50, Duration::from_secs(10)).is_some());
            std::thread::sleep(short);
            drop(one);
            assert!(waits.join().unwrap());
        });
        drop(two);
        let all = room.enter(500, short).unwrap();
        assert!(room.enter(1, short).is_none(), "it has all of the room for itself");
        drop(all);
        assert_eq!(*room.used.lock().unwrap(), 0);
    }

    #[test]
    fn a_large_picture_is_made_as_small_as_is_asked_for() {
        let sent = scaled(&png(1000, 500, png::ColorType::Rgb), 200).unwrap();
        assert_eq!((sent.mime, sent.width, sent.height), (Mime::Jpeg, 200, 100));
        assert_eq!(shown(&sent.data), Some(Mime::Jpeg));
        let again = Source::open(&sent.data).unwrap();
        assert_eq!(again.size(), Some((200, 100)));
        // One that was tall stays so.
        let tall = scaled(&png(300, 900, png::ColorType::Rgb), 90).unwrap();
        assert_eq!((tall.width, tall.height), (30, 90));
    }

    #[test]
    fn a_small_picture_is_sent_as_it_is_and_never_made_larger() {
        let small = png(40, 20, png::ColorType::Rgb);
        assert_eq!(scaled(&small, 1200).unwrap(), Picture { mime: Mime::Png, data: small, width: 40, height: 20 });
        // Its file is too large for that, and its size stays.
        let heavy = png(600, 600, png::ColorType::Rgb);
        assert!(heavy.len() > LIGHT);
        let sent = scaled(&heavy, 1200).unwrap();
        assert_eq!((sent.mime, sent.width, sent.height), (Mime::Jpeg, 600, 600));
    }

    #[test]
    fn one_that_is_seen_through_stays_a_png_while_it_is_small() {
        let glass = png(1000, 1000, png::ColorType::Rgba);
        assert_eq!(scaled(&glass, 100).unwrap().mime, Mime::Png);
        assert_eq!(scaled(&glass, 900).unwrap().mime, Mime::Jpeg);
    }

    #[test]
    fn what_is_no_picture_is_refused() {
        for bytes in [&b""[..], b"hello", b"\x89PNG\r\n\x1a\n", &png(40, 20, png::ColorType::Rgb)[..30]] {
            assert!(scaled(bytes, 100).is_err(), "{bytes:?}");
        }
    }
}
