//! What the first bytes of a picture say.

use super::pictures::PNG;
use crate::measure::read;
use crate::{Mime, Size};

#[test]
fn the_size_of_a_picture_is_read_off_its_first_bytes() {
    let size = |width, height| Size { width, height };
    assert_eq!(read(PNG), Some((Mime::Png, size(3, 2))));
    assert_eq!(read(b"GIF89a\x2c\x01\x02\0"), Some((Mime::Gif, size(300, 2))));
    let jpeg = b"\xff\xd8\xff\xe0\0\x04ab\xff\xff\xc4\0\x03x\xff\xc2\0\x11\x08\x01\x00\x02\x01\x03";
    assert_eq!(read(jpeg), Some((Mime::Jpeg, size(513, 256))));
    let webp = |rest: &[u8]| [b"RIFF\0\0\0\0WEBP".as_slice(), rest].concat();
    assert_eq!(read(&webp(b"VP8X\0\0\0\0\0\0\0\0\x2b\x01\0\x01\0\0")), Some((Mime::Webp, size(300, 2))));
    assert_eq!(read(&webp(b"VP8L\0\0\0\0\x2f\x02\x40\0\0")), Some((Mime::Webp, size(3, 2))));
    assert_eq!(read(&webp(b"VP8 \0\0\0\0\0\0\0\x9d\x01\x2a\x03\0\x02\0")), Some((Mime::Webp, size(3, 2))));
    for (whole, least) in [(PNG, 24), (jpeg, 23), (b"GIF89a\x2c\x01\x02\0", 10)] {
        assert!((0..whole.len()).all(|end| read(&whole[..end]).is_some() == (end >= least)), "{whole:?}");
    }
    let none: [&[u8]; 6] = [b"", b"hello", b"%PDF-1.7", b"\xff\xd8\xff\xd9", b"\xff\xd8\xff\xe0\xff\xff", b"GIF89a\0\0\0\0"];
    assert!(none.iter().all(|bytes| read(bytes).is_none()));
}
