//! Pictures that are put together and made small in memory: a window with the
//! pages in it, a page, or a screen. None of it is for the main thread.

use std::ffi::c_void;
use std::ptr;

use nyx_remote::{Mime, Picture};

use super::{Held, Image, MAX_PICTURE, Ref, Source};
use crate::render::Pixels;
use crate::scene::Rect;

const TOO_LARGE: &str = "this picture is too large to send";

/// AppKit's CGRect.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Area {
    pub x: f64,
    pub y: f64,
    pub w: f64,
    pub h: f64,
}

/// A picture that is drawn on. What nothing is drawn on is black.
pub(super) struct Canvas {
    context: Held,
    height: f64,
}

impl Canvas {
    pub fn new(width: u32, height: u32) -> Option<Self> {
        // SAFETY: with no memory given CoreGraphics takes its own; the colour
        // space is held for the call.
        let context = unsafe {
            let space = srgb()?;
            Held::new(CGBitmapContextCreate(ptr::null_mut(), width as usize, height as usize, 8, 0, space.0.cast_mut(), NO_ALPHA_LAST))?
        };
        unsafe { CGContextSetInterpolationQuality(context.0, HIGH) };
        Some(Self { context, height: height.into() })
    }

    /// `r` from the top left, as CoreGraphics counts from the bottom.
    fn area(&self, r: Rect) -> Area {
        let (x, y, w, h) = (f64::from(r.x), f64::from(r.y), f64::from(r.w), f64::from(r.h));
        Area { x, y: self.height - y - h, w, h }
    }

    pub fn fill(&self, r: Rect, [red, green, blue]: [f64; 3]) {
        // SAFETY: a context that is alive, as below.
        unsafe {
            CGContextSetRGBFillColor(self.context.0, red, green, blue, 1.0);
            CGContextFillRect(self.context.0, self.area(r));
        }
    }

    /// Draws `image` over all of `r`.
    pub fn draw(&self, image: &Image, r: Rect) {
        unsafe { CGContextDrawImage(self.context.0, self.area(r), image.0.0) }
    }

    pub fn image(&self) -> Option<Image> {
        Held::new(unsafe { CGBitmapContextCreateImage(self.context.0) }).map(Image)
    }
}

pub(super) fn srgb() -> Option<Held> {
    // SAFETY: the name is a constant of the framework.
    Held::new(unsafe { CGColorSpaceCreateWithName(kCGColorSpaceSRGB) })
}

/// How large `width` by `height` is with at most `max` on its longest side; never
/// larger than it is.
pub fn small(width: u32, height: u32, max: u32) -> (u32, u32) {
    let longest = width.max(height).max(1);
    if longest <= max {
        return (width.max(1), height.max(1));
    }
    let side = |side: u32| ((u64::from(side) * u64::from(max) + u64::from(longest) / 2) / u64::from(longest)).max(1) as u32;
    (side(width), side(height))
}

/// `image` as a JPEG with at most `max` on its longest side.
pub fn jpeg(image: &Image, max: u32) -> Result<Picture, String> {
    together(image, &[], max)
}

/// `image` with these over it, each in its place in `image`: a picture of
/// something, or a dark patch where one is not to be shown.
pub fn together(image: &Image, over: &[(Rect, Option<Image>)], max: u32) -> Result<Picture, String> {
    let (width, height) = small(image.width(), image.height(), max);
    let scale = width as f32 / image.width().max(1) as f32;
    let cannot = || "this picture could not be made".to_string();
    let canvas = Canvas::new(width, height).ok_or_else(cannot)?;
    let all = Rect::new(0.0, 0.0, width as f32, height as f32);
    // Under what one can see through.
    canvas.fill(all, [1.0; 3]);
    canvas.draw(image, all);
    for (r, image) in over {
        let r = Rect::new(r.x * scale, r.y * scale, r.w * scale, r.h * scale);
        match image {
            Some(image) => canvas.draw(image, r),
            None => canvas.fill(r, [0.12; 3]),
        }
    }
    let made = canvas.image().ok_or_else(cannot)?;
    let data = [0.8, 0.5].into_iter().filter_map(|quality| made.file("public.jpeg", quality)).find(|data| data.len() <= MAX_PICTURE);
    Ok(Picture { mime: Mime::Jpeg, data: data.ok_or(TOO_LARGE)?, width, height })
}

impl Image {
    /// Holds on to `image`, a CGImage.
    ///
    /// # Safety
    /// It is one, and alive for the call.
    pub unsafe fn hold(image: *const c_void) -> Option<Self> {
        if image.is_null() {
            return None;
        }
        // SAFETY: as the caller says; `Held` lets go of the count taken here.
        Held::new(unsafe { CFRetain(image) }).map(Self)
    }

    /// The picture in a file, as large as it is.
    pub fn read(file: &[u8]) -> Option<Self> {
        let source = Source::open(file)?;
        let (width, height) = source.size()?;
        source.image(width.max(height))
    }

    /// What NyX drew.
    pub fn drawn(pixels: &Pixels) -> Option<Self> {
        let Pixels { width, height, across, bytes } = pixels;
        // SAFETY: the bytes are copied into the data, which the provider and
        // then the image hold; there are `across` for each row.
        unsafe {
            let data = Held::new(super::CFDataCreate(ptr::null(), bytes.as_ptr(), bytes.len() as isize))?;
            let provider = Held::new(CGDataProviderCreateWithCFData(data.0))?;
            let space = srgb()?;
            let image = CGImageCreate(*width as usize, *height as usize, 8, 32, *across as usize, space.0.cast_mut(), BGRA, provider.0.cast_mut(), ptr::null(), false, 0);
            Held::new(image).map(Self)
        }
    }
}

/// `kCGImageAlphaNoneSkipLast`.
pub(super) const NO_ALPHA_LAST: u32 = 5;
/// `kCGBitmapByteOrder32Little` with `kCGImageAlphaPremultipliedFirst`.
const BGRA: u32 = (2 << 12) | 2;
/// `kCGInterpolationHigh`.
pub(super) const HIGH: i32 = 3;

#[link(name = "CoreFoundation", kind = "framework")]
unsafe extern "C" {
    fn CFRetain(of: Ref) -> Ref;
}

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    static kCGColorSpaceSRGB: Ref;
    fn CGColorSpaceCreateWithName(name: Ref) -> *mut c_void;
    pub(super) fn CGBitmapContextCreate(data: *mut c_void, width: usize, height: usize, bits: usize, across: usize, space: *mut c_void, info: u32) -> *mut c_void;
    fn CGBitmapContextCreateImage(context: Ref) -> Ref;
    pub(super) fn CGContextSetInterpolationQuality(context: Ref, quality: i32);
    fn CGContextSetRGBFillColor(context: Ref, red: f64, green: f64, blue: f64, alpha: f64);
    fn CGContextFillRect(context: Ref, area: Area);
    pub(super) fn CGContextDrawImage(context: Ref, area: Area, image: Ref);
    fn CGDataProviderCreateWithCFData(data: Ref) -> Ref;
    #[allow(clippy::too_many_arguments)]
    pub(super) fn CGImageCreate(
        width: usize,
        height: usize,
        bits: usize,
        bits_per_pixel: usize,
        bytes_per_row: usize,
        space: *mut c_void,
        info: u32,
        provider: *mut c_void,
        decode: *const f64,
        interpolate: bool,
        intent: i32,
    ) -> *mut c_void;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// All of one colour: blue, green, red.
    fn plain(width: u32, height: u32, [b, g, r]: [u8; 3]) -> Image {
        // With room after each row, as a GPU leaves it.
        let across = width * 4 + 64;
        let bytes = (0..across * height).map(|at| [b, g, r, 255][at as usize % 4]).collect();
        Image::drawn(&Pixels { width, height, across, bytes }).unwrap()
    }

    /// The pixel at a place of a picture, read by another reader than that wrote it.
    fn at(picture: &Picture, x: u32, y: u32) -> [u8; 3] {
        let png = Image::read(&picture.data).unwrap().file("public.png", 1.0).unwrap();
        let mut image = nyx_sight::Image::default();
        image.decode(&png).unwrap();
        let &[r, g, b] = &image.rgb[(y * image.width + x) as usize * 3..][..3] else { panic!() };
        [r, g, b]
    }

    fn near(is: [u8; 3], wanted: [u8; 3]) -> bool {
        is.iter().zip(wanted).all(|(&is, wanted)| is.abs_diff(wanted) < 12)
    }

    #[test]
    fn a_window_has_its_pages_where_they_are_and_none_that_is_private() {
        let window = plain(800, 400, [200, 0, 0]);
        let page = plain(100, 100, [0, 0, 200]);
        let over = [(Rect::new(400.0, 0.0, 400.0, 200.0), Some(page)), (Rect::new(0.0, 200.0, 200.0, 200.0), None)];
        let made = together(&window, &over, 200).unwrap();
        assert_eq!((made.mime, made.width, made.height), (Mime::Jpeg, 200, 100));
        assert!(near(at(&made, 40, 20), [0, 0, 200]), "the window: {:?}", at(&made, 40, 20));
        assert!(near(at(&made, 150, 20), [200, 0, 0]), "the page: {:?}", at(&made, 150, 20));
        assert!(near(at(&made, 150, 80), [0, 0, 200]), "under the page");
        assert!(near(at(&made, 20, 80), [31, 31, 31]), "the patch: {:?}", at(&made, 20, 80));
    }

    #[test]
    fn a_picture_keeps_its_shape_and_is_never_made_larger() {
        assert_eq!((small(2000, 1000, 1200), small(1000, 2000, 1200)), ((1200, 600), (600, 1200)));
        assert_eq!((small(300, 200, 1200), small(5000, 1, 100)), ((300, 200), (100, 1)));
        let made = jpeg(&plain(30, 20, [0, 200, 0]), 1200).unwrap();
        assert_eq!((made.width, made.height), (30, 20));
    }
}
