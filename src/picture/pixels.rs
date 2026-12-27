//! A picture that NyX has the pixels of, made small: one that a program drew in a
//! terminal. The pixels are not copied for it. Not for the main thread.

use std::ffi::c_void;
use std::ptr;
use std::sync::Arc;

use nyx_images::Pixels;
use nyx_remote::{Mime, Picture};

use super::canvas::{Area, CGBitmapContextCreate, CGContextDrawImage, CGContextSetInterpolationQuality, CGImageCreate, Canvas, HIGH, NO_ALPHA_LAST, srgb};
use super::{Held, Image, MAX_PICTURE, READ_NOW, Ref, TOO_MANY, WAITS, small};
use crate::scene::Rect;

/// Up to so many pixels a picture without holes is written both ways, and the
/// smaller file is sent. A drawing is smaller as a PNG, and stays sharp.
const TRIED: u64 = 1_000_000;
const CANNOT: &str = "this picture could not be made";

/// `part` of `of` (where it begins, and how many pixels), or all of it, with at most
/// `max` pixels on its longest side. It is never made larger. One that can be seen
/// through is a PNG; if that is too large, it is a JPEG on the colour `under`.
pub fn pixels(of: &Arc<Pixels>, part: Option<[u32; 4]>, max: u32, under: [u8; 3]) -> Result<Picture, String> {
    let part = part.unwrap_or([0, 0, of.width, of.height]);
    let (width, height) = small(part[2], part[3], max);
    let count = u64::from(width) * u64::from(height);
    let _inside = READ_NOW.enter(count, WAITS).ok_or(TOO_MANY)?;
    let whole = (part[0], part[1], width, height) == (0, 0, of.width, of.height);
    // Made small first: what is asked of its pixels then is asked of fewer.
    let made = if whole { of.clone() } else { Arc::new(shrunk(of, part, width, height).ok_or(CANNOT)?) };
    let clear = made.rgba.as_chunks::<4>().0.iter().any(|[.., alpha]| *alpha != 255);
    let image = image(&made, [0, 0, width, height], clear).ok_or(CANNOT)?;
    let sent = |mime, data| Picture { mime, data, width, height };
    let png = (clear || count <= TRIED).then(|| image.file("public.png", 1.0)).flatten().filter(|data| data.len() <= MAX_PICTURE);
    if clear && let Some(data) = png {
        return Ok(sent(Mime::Png, data));
    }
    let flat = if clear { flat(&image, under).ok_or(CANNOT)? } else { image };
    let jpeg = [0.85, 0.5].into_iter().filter_map(|quality| flat.file("public.jpeg", quality)).find(|data| data.len() <= MAX_PICTURE);
    match (png, jpeg) {
        (Some(png), Some(jpeg)) if jpeg.len() < png.len() => Ok(sent(Mime::Jpeg, jpeg)),
        (Some(png), _) => Ok(sent(Mime::Png, png)),
        (None, Some(jpeg)) => Ok(sent(Mime::Jpeg, jpeg)),
        (None, None) => Err("this picture is too large to send".into()),
    }
}

/// `image` on a ground of this colour.
fn flat(image: &Image, under: [u8; 3]) -> Option<Image> {
    let canvas = Canvas::new(image.width(), image.height())?;
    let all = Rect::new(0.0, 0.0, image.width() as f32, image.height() as f32);
    canvas.fill(all, under.map(|part| f64::from(part) / 255.0));
    canvas.draw(image, all);
    canvas.image()
}

/// `part` of `of` drawn as large as `width` by `height`.
fn shrunk(of: &Arc<Pixels>, part: [u32; 4], width: u32, height: u32) -> Option<Pixels> {
    let image = image(of, part, true)?;
    let across = width as usize * 4;
    let mut rgba = vec![0; across * height as usize];
    // SAFETY: the memory has `across` bytes for each of the rows, and outlives the
    // context, which is let go of here.
    unsafe {
        let space = srgb()?;
        let context = Held::new(CGBitmapContextCreate(rgba.as_mut_ptr().cast(), width as usize, height as usize, 8, across, space.0.cast_mut(), PREMULTIPLIED_LAST))?;
        CGContextSetInterpolationQuality(context.0, HIGH);
        CGContextDrawImage(context.0, Area { x: 0.0, y: 0.0, w: width.into(), h: height.into() }, image.0.0);
    }
    Some(Pixels { width, height, rgba })
}

/// `part` of `of`, which it holds for as long as it is there. `clear` when one can
/// see through it.
fn image(of: &Arc<Pixels>, [x, y, w, h]: [u32; 4], clear: bool) -> Option<Image> {
    extern "C" fn release(of: *mut c_void, _: Ref, _: usize) {
        // SAFETY: the count that `into_raw` below gave away, taken back once.
        drop(unsafe { Arc::from_raw(of.cast::<Pixels>().cast_const()) });
    }
    let across = of.width as usize * 4;
    let inside = u64::from(x) + u64::from(w) <= of.width.into() && u64::from(y) + u64::from(h) <= of.height.into();
    if !inside || w == 0 || h == 0 || of.rgba.len() != across * of.height as usize {
        return None;
    }
    let bytes = &of.rgba[y as usize * across + x as usize * 4..];
    let len = (h as usize - 1) * across + w as usize * 4;
    let info = if clear { PREMULTIPLIED_LAST } else { NO_ALPHA_LAST };
    // SAFETY: `bytes` has `len` of them, which never change and are there until the
    // provider calls `release`, which it does once. The image holds the provider.
    unsafe {
        let provider = Held::new(CGDataProviderCreateWithData(Arc::into_raw(of.clone()).cast_mut().cast(), bytes[..len].as_ptr().cast(), len, release))?;
        let space = srgb()?;
        let image = CGImageCreate(w as usize, h as usize, 8, 32, across, space.0.cast_mut(), info, provider.0.cast_mut(), ptr::null(), true, 0);
        Held::new(image).map(Image)
    }
}

/// `kCGImageAlphaPremultipliedLast`, which is how they are kept.
const PREMULTIPLIED_LAST: u32 = 1;

#[link(name = "CoreGraphics", kind = "framework")]
unsafe extern "C" {
    fn CGDataProviderCreateWithData(info: *mut c_void, data: Ref, size: usize, release: extern "C" fn(*mut c_void, Ref, usize)) -> *mut c_void;
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The left half is of the first colour, the right one of the second.
    fn halves(width: u32, height: u32, colors: [[u8; 4]; 2]) -> Arc<Pixels> {
        let rgba = (0..width * height).flat_map(|at| colors[usize::from(at % width >= width / 2)]).collect();
        Arc::new(Pixels { width, height, rgba })
    }

    /// Bytes of which none is like the one before it.
    fn noise() -> impl FnMut() -> u8 {
        let mut seed = 7u32;
        move || {
            seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (seed >> 24) as u8
        }
    }

    /// The pixels of a PNG, with what one sees through.
    fn read(picture: &Picture) -> (png::ColorType, Vec<u8>) {
        assert_eq!(picture.mime, Mime::Png);
        let mut reader = png::Decoder::new(std::io::Cursor::new(&picture.data)).read_info().unwrap();
        let mut bytes = vec![0; reader.output_buffer_size().unwrap()];
        let info = reader.next_frame(&mut bytes).unwrap();
        assert_eq!((info.width, info.height), (picture.width, picture.height));
        (info.color_type, bytes)
    }

    #[test]
    fn a_drawing_is_the_same_in_the_file_and_one_that_is_large_gets_small() {
        let of = halves(40, 20, [[200, 10, 20, 255], [0, 90, 250, 255]]);
        let (kind, bytes) = read(&pixels(&of, None, 1200, [0; 3]).unwrap());
        assert_eq!((kind, &bytes[..3], &bytes[bytes.len() - 3..]), (png::ColorType::Rgb, &[200, 10, 20][..], &[0, 90, 250][..]));
        let made = pixels(&of, None, 10, [0; 3]).unwrap();
        assert_eq!((made.width, made.height), (10, 5));
        assert_eq!(Arc::strong_count(&of), 1, "nothing holds it any longer");
    }

    #[test]
    fn a_part_is_cut_out_of_it() {
        let of = halves(40, 20, [[200, 10, 20, 255], [0, 90, 250, 255]]);
        let made = pixels(&of, Some([20, 5, 20, 10]), 1200, [0; 3]).unwrap();
        assert_eq!((made.width, made.height), (20, 10));
        assert!(read(&made).1.chunks(3).all(|pixel| pixel == [0, 90, 250]));
        assert!(pixels(&of, Some([30, 5, 20, 10]), 1200, [0; 3]).is_err(), "it has no such part");
        assert_eq!(Arc::strong_count(&of), 1);
    }

    #[test]
    fn what_one_sees_through_stays_so_or_is_on_the_colour_of_the_terminal() {
        // Half of it is not there, the other is half red: premultiplied, as it is kept.
        let (kind, bytes) = read(&pixels(&halves(40, 20, [[0; 4], [128, 0, 0, 128]]), None, 1200, [0; 3]).unwrap());
        assert_eq!((kind, bytes[3], bytes[bytes.len() - 1]), (png::ColorType::Rgba, 0, 128));
        assert!(bytes[bytes.len() - 4] > 250, "{:?}", &bytes[bytes.len() - 4..]);

        let mut noise = noise();
        let rgba = (0..1200 * 1200).flat_map(|at| if at % 1200 < 600 { [0; 4] } else { [noise(), noise(), noise(), 255] }).collect();
        let made = pixels(&Arc::new(Pixels { width: 1200, height: 1200, rgba }), None, 1200, [10, 60, 30]).unwrap();
        assert_eq!(made.mime, Mime::Jpeg);
        let mut image = nyx_sight::Image::default();
        image.decode(&Image::read(&made.data).unwrap().file("public.png", 1.0).unwrap()).unwrap();
        let ground = &image.rgb[600 * 1200 * 3 + 30..][..3];
        assert!(ground.iter().zip([10, 60, 30]).all(|(is, wanted)| is.abs_diff(wanted) < 12), "{ground:?}");
    }

    #[test]
    fn a_photo_is_a_jpeg() {
        let mut noise = noise();
        let rgba = (0..400 * 300).flat_map(|_| [noise(), noise(), noise(), 255]).collect();
        let made = pixels(&Arc::new(Pixels { width: 400, height: 300, rgba }), None, 1200, [0; 3]).unwrap();
        assert_eq!((made.mime, made.width), (Mime::Jpeg, 400));
        // A few pixels of a large one are asked for, and none is not possible.
        assert!(pixels(&halves(3000, 1, [[1, 2, 3, 255]; 2]), None, 1, [0; 3]).is_ok_and(|made| (made.width, made.height) == (1, 1)));
    }
}
