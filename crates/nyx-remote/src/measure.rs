//! What the first bytes of a picture say of it: what it is, and how large.

use crate::picture::{Mime, Size};

/// What `bytes` are and how large the picture is, as far as they begin like one
/// that a phone can show.
pub(crate) fn read(bytes: &[u8]) -> Option<(Mime, Size)> {
    let (mime, size) = match bytes {
        [0x89, b'P', b'N', b'G', b'\r', b'\n', 0x1a, b'\n', ..] => (Mime::Png, png(bytes)),
        [0xff, 0xd8, 0xff, ..] => (Mime::Jpeg, jpeg(bytes)),
        [b'G', b'I', b'F', b'8', ..] => (Mime::Gif, gif(bytes)),
        [b'R', b'I', b'F', b'F', _, _, _, _, b'W', b'E', b'B', b'P', ..] => (Mime::Webp, webp(bytes)),
        _ => return None,
    };
    size.filter(|size| size.width > 0 && size.height > 0).map(|size| (mime, size))
}

/// The number of `N` bytes at `at`, the highest byte first.
fn big<const N: usize>(bytes: &[u8], at: usize) -> Option<u32> {
    Some(bytes.get(at..at + N)?.iter().fold(0, |number, byte| (number << 8) | u32::from(*byte)))
}

/// The same, the lowest byte first.
fn little<const N: usize>(bytes: &[u8], at: usize) -> Option<u32> {
    Some(bytes.get(at..at + N)?.iter().rev().fold(0, |number, byte| (number << 8) | u32::from(*byte)))
}

fn png(bytes: &[u8]) -> Option<Size> {
    if bytes.get(12..16)? != b"IHDR" {
        return None;
    }
    Some(Size { width: big::<4>(bytes, 16)?, height: big::<4>(bytes, 20)? })
}

fn gif(bytes: &[u8]) -> Option<Size> {
    Some(Size { width: little::<2>(bytes, 6)?, height: little::<2>(bytes, 8)? })
}

/// It is in the first segment that begins a frame.
fn jpeg(bytes: &[u8]) -> Option<Size> {
    let mut at = 2;
    loop {
        if *bytes.get(at)? != 0xff {
            return None;
        }
        match *bytes.get(at + 1)? {
            // Any number of these may be in front of a marker.
            0xff => at += 1,
            // These have no length.
            0x01 | 0xd0..=0xd7 => at += 2,
            0xc0..=0xc3 | 0xc5..=0xc7 | 0xc9..=0xcb | 0xcd..=0xcf => return Some(Size { width: big::<2>(bytes, at + 7)?, height: big::<2>(bytes, at + 5)? }),
            // The picture itself, or its end.
            0xd9 | 0xda => return None,
            _ => at += 2 + big::<2>(bytes, at + 2)? as usize,
        }
    }
}

fn webp(bytes: &[u8]) -> Option<Size> {
    match bytes.get(12..16)? {
        b"VP8X" => Some(Size { width: little::<3>(bytes, 24)? + 1, height: little::<3>(bytes, 27)? + 1 }),
        b"VP8L" => {
            let bits = little::<4>(bytes, 21)?;
            Some(Size { width: (bits & 0x3fff) + 1, height: ((bits >> 14) & 0x3fff) + 1 })
        }
        b"VP8 " => Some(Size { width: little::<2>(bytes, 26)? & 0x3fff, height: little::<2>(bytes, 28)? & 0x3fff }),
        _ => None,
    }
}
