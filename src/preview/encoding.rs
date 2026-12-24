use std::borrow::Cow;
use std::io::Read;

// Text encodings.

/// How a text file is encoded, from its first bytes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Encoding {
    /// UTF-8, or anything else, read as UTF-8; `bom` is its length.
    Utf8 { bom: usize },
    /// UTF-16 (Excel's "Unicode text"), little or big endian.
    Utf16 { le: bool, bom: usize },
}

/// The encoding of a file that starts with `head`: a byte order mark says;
/// without one, NUL bytes in most even or odd places and hardly any in
/// the others (mostly ASCII text in UTF-16) say UTF-16. UTF-8 otherwise.
pub(super) fn encoding(head: &[u8]) -> Encoding {
    if head.starts_with(b"\xEF\xBB\xBF") {
        return Encoding::Utf8 { bom: 3 };
    }
    if head.starts_with(b"\xFF\xFE") {
        return Encoding::Utf16 { le: true, bom: 2 };
    }
    if head.starts_with(b"\xFE\xFF") {
        return Encoding::Utf16 { le: false, bom: 2 };
    }
    let pairs = head[..head.len().min(4096)].as_chunks::<2>().0;
    let n = pairs.len();
    if n >= 2 {
        let (mut even, mut odd) = (0, 0);
        for p in pairs {
            even += usize::from(p[0] == 0);
            odd += usize::from(p[1] == 0);
        }
        if even * 16 <= n && odd * 10 >= n * 7 {
            return Encoding::Utf16 { le: true, bom: 0 };
        }
        if odd * 16 <= n && even * 10 >= n * 7 {
            return Encoding::Utf16 { le: false, bom: 0 };
        }
    }
    Encoding::Utf8 { bom: 0 }
}

/// UTF-16 bytes as text; a broken pair or a lone last byte becomes U+FFFD.
pub(super) fn utf16_text(bytes: &[u8], le: bool) -> String {
    let units = bytes.as_chunks::<2>().0.iter().map(|&p| if le { u16::from_le_bytes(p) } else { u16::from_be_bytes(p) });
    let mut text: String = char::decode_utf16(units).map(|c| c.unwrap_or(char::REPLACEMENT_CHARACTER)).collect();
    if bytes.len() % 2 == 1 {
        text.push(char::REPLACEMENT_CHARACTER);
    }
    text
}

/// A whole text file's bytes as text, in the encoding its start says,
/// without its byte order mark.
pub(super) fn file_text(bytes: &[u8]) -> Cow<'_, str> {
    match encoding(bytes) {
        Encoding::Utf8 { bom } => String::from_utf8_lossy(&bytes[bom..]),
        Encoding::Utf16 { le, bom } => utf16_text(&bytes[bom..], le).into(),
    }
}

/// Reads UTF-16 from `inner` as UTF-8, a piece at a time.
pub(super) struct Utf16<R> {
    inner: R,
    le: bool,
    /// Bytes read and not yet made text: an odd byte, a high surrogate.
    raw: Vec<u8>,
    out: Vec<u8>,
    at: usize,
    done: bool,
}

impl<R: Read> Utf16<R> {
    pub(super) fn new(inner: R, le: bool) -> Self {
        Utf16 { inner, le, raw: Vec::new(), out: Vec::new(), at: 0, done: false }
    }

    /// The next piece of text into `out`; false at the end.
    fn fill(&mut self) -> std::io::Result<bool> {
        self.out.clear();
        self.at = 0;
        while self.out.is_empty() {
            if self.done {
                return Ok(false);
            }
            let mut buf = [0u8; 32 << 10];
            let n = self.inner.read(&mut buf)?;
            self.raw.extend_from_slice(&buf[..n]);
            let mut keep = self.raw.len() % 2;
            if n == 0 {
                self.done = true;
            } else if self.raw.len() >= 2 + keep {
                // A high surrogate at the end waits for its pair.
                let at = self.raw.len() - keep - 2;
                let p = [self.raw[at], self.raw[at + 1]];
                let unit = if self.le { u16::from_le_bytes(p) } else { u16::from_be_bytes(p) };
                if (0xD800..0xDC00).contains(&unit) {
                    keep += 2;
                }
            }
            let ready = if self.done { self.raw.len() } else { self.raw.len() - keep };
            let text = utf16_text(&self.raw[..ready], self.le);
            self.out.extend_from_slice(text.as_bytes());
            self.raw.drain(..ready);
        }
        Ok(true)
    }
}

impl<R: Read> Read for Utf16<R> {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        if self.at == self.out.len() && !self.fill()? {
            return Ok(0);
        }
        let n = buf.len().min(self.out.len() - self.at);
        buf[..n].copy_from_slice(&self.out[self.at..self.at + n]);
        self.at += n;
        Ok(n)
    }
}
