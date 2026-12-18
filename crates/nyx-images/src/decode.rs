//! Image decoding to premultiplied RGBA8, with limits on every allocation.

use std::io::{Cursor, Read};
use std::num::NonZeroU64;

/// Largest width or height accepted, in pixels.
pub const MAX_DIM: u32 = 10_000;

/// Decoded image, premultiplied RGBA8, rows top to bottom.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pixels {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

impl Pixels {
    pub fn bytes(&self) -> usize {
        self.rgba.len()
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Format {
    Png,
    Jpeg,
    Gif,
}

/// Recognizes an encoded image by its signature.
pub fn sniff(data: &[u8]) -> Option<Format> {
    if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some(Format::Png)
    } else if data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        Some(Format::Jpeg)
    } else if data.starts_with(b"GIF87a") || data.starts_with(b"GIF89a") {
        Some(Format::Gif)
    } else {
        None
    }
}

/// Bytes a decoded image of this size takes, if its size is acceptable.
pub fn checked_size(width: u32, height: u32) -> Result<usize, String> {
    if width == 0 || height == 0 {
        return Err("EINVAL:image has no pixels".into());
    }
    if width > MAX_DIM || height > MAX_DIM {
        return Err(format!("EINVAL:image too large ({width}x{height})"));
    }
    Ok(width as usize * height as usize * 4)
}

/// Width and height from the image header, without decoding pixels.
pub fn dimensions(format: Format, data: &[u8]) -> Result<(u32, u32), String> {
    let (w, h) = match format {
        Format::Png => {
            let decoder = png::Decoder::new(Cursor::new(data));
            let reader = decoder.read_info().map_err(|e| format!("EBADF:png: {e}"))?;
            let info = reader.info();
            (info.width, info.height)
        }
        Format::Jpeg => {
            let mut decoder =
                zune_jpeg::JpegDecoder::new(zune_core::bytestream::ZCursor::new(data));
            decoder
                .decode_headers()
                .map_err(|e| format!("EBADF:jpeg: {e:?}"))?;
            let info = decoder.info().ok_or("EBADF:jpeg: no header")?;
            (info.width as u32, info.height as u32)
        }
        Format::Gif => {
            let decoder = gif::DecodeOptions::new()
                .read_info(data)
                .map_err(|e| format!("EBADF:gif: {e}"))?;
            (decoder.width() as u32, decoder.height() as u32)
        }
    };
    checked_size(w, h)?;
    Ok((w, h))
}

/// Decodes a PNG, JPEG or (first frame of a) GIF.
pub fn decode(format: Format, data: &[u8]) -> Result<Pixels, String> {
    let (width, height) = dimensions(format, data)?;
    let size = checked_size(width, height)?;
    let mut rgba = match format {
        Format::Png => decode_png(data, size)?,
        Format::Jpeg => decode_jpeg(data, width, height)?,
        Format::Gif => decode_gif(data, width, height)?,
    };
    if rgba.len() != size {
        return Err("EBADF:decoded size mismatch".into());
    }
    premultiply(&mut rgba);
    Ok(Pixels {
        width,
        height,
        rgba,
    })
}

fn decode_png(data: &[u8], size: usize) -> Result<Vec<u8>, String> {
    let limits = png::Limits {
        bytes: size.saturating_mul(2).max(1 << 20),
    };
    let mut decoder = png::Decoder::new_with_limits(Cursor::new(data), limits);
    decoder.set_transformations(png::Transformations::normalize_to_color8());
    let mut reader = decoder.read_info().map_err(|e| format!("EBADF:png: {e}"))?;
    let len = reader.output_buffer_size().ok_or("EBADF:png: too large")?;
    if len > size {
        return Err("EBADF:png: unexpected layout".into());
    }
    let mut buf = vec![0; len];
    let out = reader
        .next_frame(&mut buf)
        .map_err(|e| format!("EBADF:png: {e}"))?;
    buf.truncate(out.buffer_size());
    let pixels = (out.width as usize) * (out.height as usize);
    let rgba = match out.color_type {
        png::ColorType::Rgba => buf,
        png::ColorType::Rgb => expand(&buf, pixels, 3, |p, o| {
            o.copy_from_slice(&[p[0], p[1], p[2], 255])
        }),
        png::ColorType::GrayscaleAlpha => expand(&buf, pixels, 2, |p, o| {
            o.copy_from_slice(&[p[0], p[0], p[0], p[1]])
        }),
        png::ColorType::Grayscale => expand(&buf, pixels, 1, |p, o| {
            o.copy_from_slice(&[p[0], p[0], p[0], 255])
        }),
        png::ColorType::Indexed => return Err("EBADF:png: palette not expanded".into()),
    };
    Ok(rgba)
}

fn expand(src: &[u8], pixels: usize, bpp: usize, f: impl Fn(&[u8], &mut [u8])) -> Vec<u8> {
    let mut out = vec![0; pixels * 4];
    for (p, o) in src.chunks_exact(bpp).zip(out.as_chunks_mut::<4>().0) {
        f(p, o);
    }
    out
}

fn decode_jpeg(data: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let options = zune_core::options::DecoderOptions::default()
        .set_max_width(MAX_DIM as usize)
        .set_max_height(MAX_DIM as usize)
        .jpeg_set_out_colorspace(zune_core::colorspace::ColorSpace::RGBA);
    let mut decoder = zune_jpeg::JpegDecoder::new_with_options(
        zune_core::bytestream::ZCursor::new(data),
        options,
    );
    let out = decoder.decode().map_err(|e| format!("EBADF:jpeg: {e:?}"))?;
    if out.len() != width as usize * height as usize * 4 {
        return Err("EBADF:jpeg: unexpected size".into());
    }
    Ok(out)
}

fn decode_gif(data: &[u8], width: u32, height: u32) -> Result<Vec<u8>, String> {
    let size = width as usize * height as usize * 4;
    let mut options = gif::DecodeOptions::new();
    options.set_color_output(gif::ColorOutput::RGBA);
    let limit = NonZeroU64::new(size as u64 * 2)
        .map_or(gif::MemoryLimit::Unlimited, gif::MemoryLimit::Bytes);
    options.set_memory_limit(limit);
    let mut decoder = options
        .read_info(data)
        .map_err(|e| format!("EBADF:gif: {e}"))?;
    let frame = decoder
        .read_next_frame()
        .map_err(|e| format!("EBADF:gif: {e}"))?
        .ok_or("EBADF:gif: no frames")?;
    // The first frame may cover only part of the logical screen.
    let mut out = vec![0; size];
    let (fw, fh) = (frame.width as usize, frame.height as usize);
    let (left, top) = (frame.left as usize, frame.top as usize);
    if frame.buffer.len() < fw * fh * 4 {
        return Err("EBADF:gif: short frame".into());
    }
    let (w, h) = (width as usize, height as usize);
    let cols = fw.min(w.saturating_sub(left));
    for y in 0..fh.min(h.saturating_sub(top)) {
        if cols == 0 {
            break;
        }
        let src = &frame.buffer[y * fw * 4..(y * fw + cols) * 4];
        let dst = ((top + y) * w + left) * 4;
        out[dst..dst + cols * 4].copy_from_slice(src);
    }
    Ok(out)
}

/// Raw 24 or 32 bit pixels as sent by kitty clients (f=24, f=32).
pub fn raw(data: &[u8], width: u32, height: u32, bpp: usize) -> Result<Pixels, String> {
    let size = checked_size(width, height)?;
    let pixels = size / 4;
    let needed = pixels * bpp;
    if data.len() < needed {
        return Err(format!("ENODATA:need {needed} bytes, got {}", data.len()));
    }
    let mut rgba = if bpp == 4 {
        data[..needed].to_vec()
    } else {
        expand(&data[..needed], pixels, 3, |p, o| {
            o.copy_from_slice(&[p[0], p[1], p[2], 255])
        })
    };
    premultiply(&mut rgba);
    Ok(Pixels {
        width,
        height,
        rgba,
    })
}

/// Inflates zlib data, failing once the output passes `limit` bytes.
pub fn inflate(data: &[u8], limit: usize) -> Result<Vec<u8>, String> {
    let mut out = Vec::new();
    let mut reader = flate2::read::ZlibDecoder::new(data).take(limit as u64 + 1);
    reader
        .read_to_end(&mut out)
        .map_err(|e| format!("EINVAL:zlib: {e}"))?;
    if out.len() > limit {
        return Err("EFBIG:inflated data too large".into());
    }
    Ok(out)
}

fn premultiply(rgba: &mut [u8]) {
    for p in rgba.as_chunks_mut::<4>().0 {
        let a = p[3] as u16;
        if a != 255 {
            for c in &mut p[..3] {
                *c = ((*c as u16 * a + 127) / 255) as u8;
            }
        }
    }
}
