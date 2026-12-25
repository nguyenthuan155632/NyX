//! Pixels: 8-bit RGB, rows top to bottom.
//!
//! A page is opaque, so there is no alpha: a quarter less memory to write,
//! compare and copy for every frame.

use std::io::Cursor;

use zune_core::bytestream::ZCursor;
use zune_core::colorspace::ColorSpace;
use zune_core::options::DecoderOptions;

use crate::coords::Rect;
use crate::error::{Error, Result};

/// Largest width or height accepted, in pixels.
pub const MAX_DIM: u32 = 10_000;

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Image {
    pub width: u32,
    pub height: u32,
    /// `width * height * 3` bytes.
    pub rgb: Vec<u8>,
}

impl Image {
    /// Bytes in a row.
    pub fn stride(&self) -> usize {
        self.width as usize * 3
    }

    pub fn bounds(&self) -> Rect<u32> {
        Rect::new(0, 0, self.width, self.height)
    }

    /// Reads a PNG or JPEG file into this image, reusing its memory. On an
    /// error the pixels are left undefined.
    ///
    /// nyx-images' decoder makes new RGBA buffers for every image and
    /// premultiplies them; at 30 frames a second that is 250 MB/s of memory
    /// written for nothing.
    pub fn decode(&mut self, file: &[u8]) -> Result<()> {
        if file.starts_with(b"\x89PNG") {
            self.decode_png(file)
        } else {
            self.decode_jpeg(file)
        }
    }

    fn resize_to(&mut self, width: usize, height: usize) -> Result<()> {
        let max = MAX_DIM as usize;
        if width == 0 || height == 0 || width > max || height > max {
            return Err(Error::Bad(format!("image of {width}x{height}")));
        }
        self.width = width as u32;
        self.height = height as u32;
        self.rgb.resize(width * height * 3, 0);
        Ok(())
    }

    fn decode_jpeg(&mut self, file: &[u8]) -> Result<()> {
        let bad = |e: zune_jpeg::errors::DecodeErrors| Error::Bad(format!("jpeg: {e:?}"));
        let options = DecoderOptions::default()
            .set_max_width(MAX_DIM as usize)
            .set_max_height(MAX_DIM as usize)
            .jpeg_set_out_colorspace(ColorSpace::RGB);
        let mut decoder = zune_jpeg::JpegDecoder::new_with_options(ZCursor::new(file), options);
        decoder.decode_headers().map_err(bad)?;
        let info = decoder
            .info()
            .ok_or_else(|| Error::Bad("jpeg without a header".into()))?;
        self.resize_to(info.width.into(), info.height.into())?;
        decoder.decode_into(&mut self.rgb).map_err(bad)
    }

    fn decode_png(&mut self, file: &[u8]) -> Result<()> {
        let bad = |e: png::DecodingError| Error::Bad(format!("png: {e}"));
        let mut decoder = png::Decoder::new(Cursor::new(file));
        decoder.ignore_checksums(true);
        let mut reader = decoder.read_info().map_err(bad)?;
        let (width, height) = reader.info().size();
        let layout = reader.output_color_type();
        self.resize_to(width as usize, height as usize)?;
        match layout {
            (png::ColorType::Rgb, png::BitDepth::Eight) => {
                reader.next_frame(&mut self.rgb).map_err(bad)?;
            }
            (png::ColorType::Rgba, png::BitDepth::Eight) => {
                let mut rows = self.rgb.chunks_exact_mut(width as usize * 3);
                while let Some(row) = reader.next_row().map_err(bad)? {
                    let Some(out) = rows.next() else { break };
                    let pixels = row.data().as_chunks::<4>().0;
                    for (p, o) in pixels.iter().zip(out.as_chunks_mut::<3>().0) {
                        *o = [p[0], p[1], p[2]];
                    }
                }
            }
            other => return Err(Error::Bad(format!("png layout {other:?}"))),
        }
        Ok(())
    }

    /// Copies `part` of an image of the same size over this one.
    pub fn copy_part(&mut self, from: &Image, part: Rect<u32>) {
        let stride = self.stride();
        let (x, len) = (part.x as usize * 3, part.width as usize * 3);
        for y in part.y as usize..part.bottom() as usize {
            let at = y * stride + x;
            self.rgb[at..at + len].copy_from_slice(&from.rgb[at..at + len]);
        }
    }

    /// `part` of this image, scaled down to `width` by `height` by averaging
    /// the pixels each new one covers. Never scales up.
    pub fn crop(&self, part: Rect<u32>, width: u32, height: u32) -> Image {
        let width = width.clamp(1, part.width);
        let height = height.clamp(1, part.height);
        let mut out = Image {
            width,
            height,
            rgb: Vec::with_capacity(width as usize * height as usize * 3),
        };
        let row = |y: u32| {
            let at = y as usize * self.stride() + part.x as usize * 3;
            &self.rgb[at..at + part.width as usize * 3]
        };
        if (width, height) == (part.width, part.height) {
            for y in part.y..part.bottom() {
                out.rgb.extend_from_slice(row(y));
            }
            return out;
        }
        let (across, down) = (part.width / width, part.height / height);
        if (across * width, down * height) == (part.width, part.height) && across.max(down) <= 16 {
            self.average(part, across, down, &mut out.rgb);
            return out;
        }
        // Weights in 1/256 of a pixel; a row's sum is scaled down again
        // before the rows are added up, so that everything fits in 32 bits.
        let columns = spans(part.width, width);
        let mut sums = vec![0u32; width as usize * 3];
        for (first, weights) in spans(part.height, height) {
            sums.fill(0);
            let total: u32 = weights.iter().sum();
            for (y, &wy) in weights.iter().enumerate() {
                let src = row(part.y + first + y as u32);
                for ((x, wx), sum) in columns.iter().zip(sums.as_chunks_mut::<3>().0) {
                    let mut rgb = [0u32; 3];
                    let from = &src[*x as usize * 3..];
                    for (p, w) in from.as_chunks::<3>().0.iter().zip(wx) {
                        for c in 0..3 {
                            rgb[c] += p[c] as u32 * w;
                        }
                    }
                    let across: u32 = wx.iter().sum();
                    for c in 0..3 {
                        sum[c] += (rgb[c] * 16 + across / 2) / across * wy;
                    }
                }
            }
            let round = total * 8;
            out.rgb.extend(
                sums.iter()
                    .map(|s| ((s + round) / (total * 16)).min(255) as u8),
            );
        }
        out
    }

    /// `crop` where each new pixel covers exactly `across` by `down` old ones,
    /// at most 16 each way: adding up whole rows first takes a third of the
    /// time.
    fn average(&self, part: Rect<u32>, across: u32, down: u32, out: &mut Vec<u8>) {
        let (from, len) = (part.x as usize * 3, part.width as usize * 3);
        // 16 times 255 fits.
        let mut sums = vec![0u16; len];
        let area = across * down;
        for top in (part.y..part.bottom()).step_by(down as usize) {
            sums.fill(0);
            for y in top..top + down {
                let row = &self.rgb[y as usize * self.stride() + from..][..len];
                for (sum, &v) in sums.iter_mut().zip(row) {
                    *sum += u16::from(v);
                }
            }
            for square in sums.chunks_exact(across as usize * 3) {
                let mut rgb = [area / 2; 3];
                for pixel in square.as_chunks::<3>().0 {
                    for (all, &v) in rgb.iter_mut().zip(pixel) {
                        *all += u32::from(v);
                    }
                }
                out.extend(rgb.map(|v| (v / area) as u8));
            }
        }
    }

    /// This image with one pixel for each square of `by` by `by`; what is left
    /// over at the right and the bottom is dropped. Quicker than `crop`.
    pub fn reduced(&self, by: u32) -> Image {
        let (width, height) = (self.width / by.max(1), self.height / by.max(1));
        if by <= 1 || width == 0 || height == 0 {
            return self.clone();
        }
        let mut rgb = Vec::with_capacity(width as usize * height as usize * 3);
        if by == 2 {
            let across = width as usize * 6;
            for rows in self.rgb.chunks_exact(self.stride() * 2) {
                let (upper, lower) = rows.split_at(self.stride());
                let (upper, lower) = (upper[..across].as_chunks::<6>().0, lower[..across].as_chunks::<6>().0);
                rgb.extend(upper.iter().zip(lower).flat_map(|(a, b)| {
                    let mean = |c: usize| ((a[c] as u16 + a[c + 3] as u16 + b[c] as u16 + b[c + 3] as u16 + 2) / 4) as u8;
                    [mean(0), mean(1), mean(2)]
                }));
            }
            return Image { width, height, rgb };
        }
        self.crop(Rect::new(0, 0, width * by, height * by), width, height)
    }

    /// About what a JPEG shows of it, to compare one with: that keeps the light
    /// of each pixel, and the colour of four together. The thin blue letters of
    /// a link are paler there, and their surroundings bluish.
    pub fn like_jpeg(&self) -> Image {
        let (width, height) = (self.width as usize, self.height as usize);
        let (across, down) = (width.div_ceil(2), height.div_ceil(2));
        let light = |dot: &[u8]| (77 * dot[0] as i32 + 150 * dot[1] as i32 + 29 * dot[2] as i32 + 128) >> 8;
        // How far the samples of four pixels are from their light, summed up.
        let mut colours = Vec::with_capacity(across * down);
        for (row, column) in (0..down).flat_map(|row| (0..across).map(move |column| (row, column))) {
            let mut sum = [0i32; 3];
            for (y, x) in [(0, 0), (0, 1), (1, 0), (1, 1)] {
                let (x, y) = ((column * 2 + x).min(width - 1), (row * 2 + y).min(height - 1));
                let dot = &self.rgb[(y * width + x) * 3..][..3];
                let light = light(dot);
                (0..3).for_each(|c| sum[c] += dot[c] as i32 - light);
            }
            colours.push(sum);
        }
        // Between two of these it is mixed, by how near they are.
        let near = |at: usize, most: usize| (at / 2, if at.is_multiple_of(2) { (at / 2).saturating_sub(1) } else { (at / 2 + 1).min(most - 1) });
        let mut rgb = Vec::with_capacity(self.rgb.len());
        for (y, row) in self.rgb.chunks_exact(self.stride().max(1)).enumerate() {
            let (own, other) = near(y, down);
            let (own, other) = (&colours[own * across..][..across], &colours[other * across..][..across]);
            for (x, dot) in row.as_chunks::<3>().0.iter().enumerate() {
                let (a, b) = near(x, across);
                let light = light(dot);
                rgb.extend((0..3).map(|c| {
                    let colour = 9 * own[a][c] + 3 * own[b][c] + 3 * other[a][c] + other[b][c];
                    (light + (colour + 32).div_euclid(64)).clamp(0, 255) as u8
                }));
            }
        }
        Image { width: self.width, height: self.height, rgb }
    }

    /// Takes in a picture whose pixels have four bytes, blue, green, red and one
    /// of no meaning, with `across` bytes from one row to the next: what
    /// [`reduced`](Self::reduced) by `by` makes of it. By 2 in one go, which is
    /// the usual on a sharp screen. False when it has fewer bytes than that.
    pub fn read_bgra(&mut self, bytes: &[u8], (width, height): (u32, u32), across: usize, by: u32) -> bool {
        let (w, h) = (width as usize, height as usize);
        if w == 0 || h == 0 || across < w * 4 || bytes.len() < across * (h - 1) + w * 4 {
            return false;
        }
        if by == 2 && w > 1 && h > 1 {
            (self.width, self.height) = (width / 2, height / 2);
            let row = w / 2;
            self.rgb.resize(row * (h / 2) * 3, 0);
            for (rows, to) in bytes.chunks(across * 2).zip(self.rgb.chunks_exact_mut(row * 3)) {
                let (upper, lower) = rows.split_at(across);
                let (upper, lower) = (upper[..row * 8].as_chunks::<8>().0, lower[..row * 8].as_chunks::<8>().0);
                for ((a, b), to) in upper.iter().zip(lower).zip(to.as_chunks_mut::<3>().0) {
                    *to = mean(*a, *b);
                }
            }
            return true;
        }
        (self.width, self.height) = (width, height);
        self.rgb.resize(w * h * 3, 0);
        for (row, to) in bytes.chunks(across).zip(self.rgb.chunks_exact_mut(w * 3)) {
            for (from, to) in row.as_chunks::<4>().0.iter().zip(to.as_chunks_mut::<3>().0) {
                *to = [from[2], from[1], from[0]];
            }
        }
        if by > 1 {
            *self = self.reduced(by);
        }
        true
    }

    /// Paints `part` in one colour.
    pub fn blank(&mut self, part: Rect<u32>, colour: [u8; 3]) {
        let stride = self.stride();
        let (right, bottom) = (part.right().min(self.width), part.bottom().min(self.height));
        for y in part.y..bottom {
            let row = &mut self.rgb[y as usize * stride..][..stride];
            for pixel in &mut row.as_chunks_mut::<3>().0[part.x.min(right) as usize..right as usize] {
                *pixel = colour;
            }
        }
    }

    /// This image as a PNG file.
    pub fn to_png(&self) -> Result<Vec<u8>> {
        let bad = |e: png::EncodingError| Error::Bad(format!("png: {e}"));
        let mut out = Vec::new();
        let mut encoder = png::Encoder::new(&mut out, self.width, self.height);
        encoder.set_color(png::ColorType::Rgb);
        encoder.set_depth(png::BitDepth::Eight);
        encoder.set_compression(png::Compression::Fast);
        let mut writer = encoder.write_header().map_err(bad)?;
        writer.write_image_data(&self.rgb).map_err(bad)?;
        writer.finish().map_err(bad)?;
        Ok(out)
    }
}

/// The mean of two pixels of blue, green, red and one more, and the two below
/// them, as red, green and blue. A colour of all in one word, with 16 bits
/// for each: a third of the time that byte by byte takes.
fn mean(upper: [u8; 8], lower: [u8; 8]) -> [u8; 3] {
    const EVEN: u64 = 0x00ff_00ff_00ff_00ff;
    let (upper, lower) = (u64::from_le_bytes(upper), u64::from_le_bytes(lower));
    // Two pixels in the word, then their sum in half of it. Four times 255 is
    // far from the next colour.
    let sum = |two: u64| (two as u32) + (two >> 32) as u32;
    let others = sum((upper & EVEN) + (lower & EVEN)) + 0x0002_0002;
    let green = sum((upper >> 8 & EVEN) + (lower >> 8 & EVEN)) + 2;
    [(others >> 18) as u8, (green >> 2) as u8, ((others & 0xffff) >> 2) as u8]
}

/// For each of `to` new pixels along an axis of `from`: the first old pixel
/// it covers, and how much of that and the following ones, in 1/256.
fn spans(from: u32, to: u32) -> Vec<(u32, Vec<u32>)> {
    let edge = |i: u32| (i as u64 * from as u64 * 256 / to as u64) as u32;
    (0..to)
        .map(|i| {
            let (start, end) = (edge(i), edge(i + 1));
            let first = start / 256;
            let weights = (first..end.div_ceil(256))
                .map(|p| end.min((p + 1) * 256) - start.max(p * 256))
                .collect();
            (first, weights)
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reducing_is_what_cropping_all_of_it_would_be() {
        for (w, h, by) in [(40, 30, 1), (40, 30, 2), (41, 31, 2), (42, 30, 3)] {
            let image = gradient(w, h);
            let small = image.reduced(by);
            assert_eq!((small.width, small.height), (w / by, h / by));
            let slow = image.crop(Rect::new(0, 0, small.width * by, small.height * by), small.width, small.height);
            assert!(small.rgb.iter().zip(&slow.rgb).all(|(a, b)| a.abs_diff(*b) <= 1), "{w}x{h} by {by}");
        }
    }

    #[test]
    fn a_jpeg_keeps_the_light_of_a_line_and_spreads_its_colour() {
        // One colour is what it was, also where a size is odd.
        for (w, h) in [(8, 6), (7, 5), (1, 1), (0, 0)] {
            let plain = Image { width: w, height: h, rgb: [30, 60, 200].repeat((w * h) as usize) };
            assert_eq!(plain.like_jpeg(), plain);
        }
        // A blue line, one pixel wide, on white.
        let mut line = Image { width: 9, height: 4, rgb: vec![255; 9 * 4 * 3] };
        (0..4).for_each(|y| line.rgb[(y * 9 + 4) * 3..][..3].copy_from_slice(&[0, 0, 238]));
        let seen = line.like_jpeg();
        let dot = |x: usize| <[u8; 3]>::try_from(&seen.rgb[x * 3..][..3]).unwrap();
        assert_eq!(dot(0), [255; 3]);
        assert!(dot(4)[2] < 170 && dot(5)[0] < 250 && dot(5)[2] == 255, "{:?} {:?}", dot(4), dot(5));
        let light = |[r, g, b]: [u8; 3]| (77 * r as i32 + 150 * g as i32 + 29 * b as i32) / 256;
        assert!((light(dot(4)) - 27).abs() < 12, "{:?}", dot(4));
    }

    #[test]
    fn four_bytes_a_pixel_are_reduced_as_three_are() {
        // Reused from one to the next, as frames are.
        let mut read = Image::default();
        for (w, h) in [(40, 30), (41, 31), (64, 1), (1, 9), (2, 2), (3, 2)] {
            let mut image = gradient(w, h);
            for (n, v) in image.rgb.iter_mut().enumerate() {
                *v = ((n as u32).wrapping_mul(2_654_435_761) >> 13) as u8;
            }
            for more in [0, 12] {
                let row = |row: &[u8]| row.as_chunks::<3>().0.iter().flat_map(|[r, g, b]| [*b, *g, *r, 9]).chain(vec![7; more]).collect::<Vec<u8>>();
                let mut bytes: Vec<u8> = image.rgb.chunks(image.stride()).flat_map(row).collect();
                // The last row may end with its last pixel.
                bytes.truncate(bytes.len() - more);
                let across = w as usize * 4 + more;
                for by in 1..=5 {
                    assert!(read.read_bgra(&bytes, (w, h), across, by));
                    assert!(read == image.reduced(by), "{w}x{h} by {by}, {more} more");
                }
                assert!(!read.read_bgra(&bytes[1..], (w, h), across, 2) && !read.read_bgra(&bytes, (w, h), w as usize * 4 - 1, 2));
            }
        }
        assert!(!read.read_bgra(&[], (0, 0), 0, 2));
    }

    #[test]
    fn whole_factors_give_the_mean_of_each_square() {
        let image = gradient(60, 48);
        for (across, down) in [(2, 2), (3, 3), (3, 2), (1, 4), (12, 12)] {
            let part = Rect::new(7, 5, 3 * across, 2 * down);
            let small = image.crop(part, 3, 2);
            assert_eq!((small.width, small.height), (3, 2));
            for (i, &got) in small.rgb.iter().enumerate() {
                let (x, y, c) = (i as u32 / 3 % 3, i as u32 / 9, i % 3);
                let of = |dx: u32, dy: u32| {
                    let at = (part.y + y * down + dy) * 60 + part.x + x * across + dx;
                    u32::from(image.rgb[at as usize * 3 + c])
                };
                let sum: u32 = (0..down).flat_map(|dy| (0..across).map(move |dx| (dx, dy))).map(|(dx, dy)| of(dx, dy)).sum();
                assert_eq!(u32::from(got), (sum + across * down / 2) / (across * down), "{across}x{down} at {i}");
            }
        }
    }

    #[test]
    fn painting_stays_inside() {
        let mut image = gradient(8, 6);
        let was = image.clone();
        image.blank(Rect::new(6, 4, 10, 10), [1, 2, 3]);
        assert_eq!(image.rgb[(4 * 8 + 6) * 3..][..3], [1, 2, 3]);
        assert_eq!(image.rgb[..(4 * 8 + 6) * 3], was.rgb[..(4 * 8 + 6) * 3]);
        image.blank(Rect::new(20, 20, 4, 4), [0; 3]);
    }

    fn gradient(width: u32, height: u32) -> Image {
        let rgb = (0..height)
            .flat_map(|y| (0..width).flat_map(move |x| [x as u8, y as u8, (x ^ y) as u8]))
            .collect();
        Image { width, height, rgb }
    }

    #[test]
    fn png_round_trip_reuses_the_buffer() {
        let image = gradient(200, 100);
        let file = image.to_png().unwrap();
        let mut back = gradient(300, 300);
        let at = back.rgb.as_ptr();
        back.decode(&file).unwrap();
        assert_eq!(back, image);
        assert_eq!(back.rgb.as_ptr(), at);
    }

    #[test]
    fn png_with_alpha_loses_it() {
        let mut file = Vec::new();
        let mut encoder = png::Encoder::new(&mut file, 2, 1);
        encoder.set_color(png::ColorType::Rgba);
        let mut writer = encoder.write_header().unwrap();
        writer
            .write_image_data(&[1, 2, 3, 255, 4, 5, 6, 255])
            .unwrap();
        writer.finish().unwrap();
        let mut image = Image::default();
        image.decode(&file).unwrap();
        assert_eq!(image.rgb, [1, 2, 3, 4, 5, 6]);
    }

    #[test]
    fn damaged_files_are_errors() {
        let file = gradient(50, 50).to_png().unwrap();
        for file in [&file[..file.len() / 2], b"\x89PNG", b"\xff\xd8\xff", b""] {
            assert!(Image::default().decode(file).is_err());
        }
    }

    #[test]
    fn crops_are_exact_at_full_size() {
        let image = gradient(64, 48);
        let crop = image.crop(Rect::new(5, 7, 20, 10), 20, 10);
        for y in 0..10u32 {
            for x in 0..20u32 {
                let at = (y as usize * 20 + x as usize) * 3;
                let (ox, oy) = (x + 5, y + 7);
                assert_eq!(crop.rgb[at..at + 3], [ox as u8, oy as u8, (ox ^ oy) as u8]);
            }
        }
    }

    #[test]
    fn scaling_down_averages() {
        let image = Image {
            width: 4,
            height: 2,
            rgb: [[0u8; 3], [100; 3], [200; 3], [255; 3]].concat().repeat(2),
        };
        let half = image.crop(image.bounds(), 2, 1);
        assert_eq!(half.rgb, [50, 50, 50, 228, 228, 228]);
        // A flat image stays flat at any ratio, white included.
        for level in [0, 7, 255] {
            let flat = Image {
                width: 97,
                height: 61,
                rgb: vec![level; 97 * 61 * 3],
            };
            for (w, h) in [(96, 60), (50, 33), (1, 1), (13, 61)] {
                assert!(
                    flat.crop(flat.bounds(), w, h)
                        .rgb
                        .iter()
                        .all(|&b| b == level)
                );
            }
        }
    }
}
