//! Incremental base64 decoding for payloads that arrive in pieces.
//!
//! Bytes outside the alphabet are skipped. Padding ends a group, so payloads
//! whose chunks were each encoded (and padded) separately decode correctly.

const INVALID: u8 = 0xFF;

const fn table() -> [u8; 256] {
    let mut t = [INVALID; 256];
    let mut i = 0;
    while i < 26 {
        t[b'A' as usize + i] = i as u8;
        t[b'a' as usize + i] = 26 + i as u8;
        i += 1;
    }
    let mut d = 0;
    while d < 10 {
        t[b'0' as usize + d] = 52 + d as u8;
        d += 1;
    }
    t[b'+' as usize] = 62;
    t[b'/' as usize] = 63;
    // URL-safe alphabet too.
    t[b'-' as usize] = 62;
    t[b'_' as usize] = 63;
    t
}

static TABLE: [u8; 256] = table();

/// The decoded output would exceed its limit.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Overflow;

#[derive(Debug, Default, Clone)]
pub struct Decoder {
    acc: u32,
    bits: u32,
}

impl Decoder {
    /// Decodes `input` onto `out`, which may not grow past `limit` bytes.
    pub fn feed(&mut self, input: &[u8], out: &mut Vec<u8>, limit: usize) -> Result<(), Overflow> {
        // Whole groups of four take the fast path when nothing is pending.
        let mut rest = input;
        if self.bits == 0 {
            let groups = rest.len() / 4;
            let room = limit.saturating_sub(out.len()) / 3;
            out.reserve(groups.min(room) * 3);
            let mut i = 0;
            while i + 4 <= rest.len() {
                let q = [
                    TABLE[rest[i] as usize],
                    TABLE[rest[i + 1] as usize],
                    TABLE[rest[i + 2] as usize],
                    TABLE[rest[i + 3] as usize],
                ];
                if q.contains(&INVALID) {
                    break;
                }
                if out.len() + 3 > limit {
                    return Err(Overflow);
                }
                let n =
                    (q[0] as u32) << 18 | (q[1] as u32) << 12 | (q[2] as u32) << 6 | q[3] as u32;
                out.extend_from_slice(&[(n >> 16) as u8, (n >> 8) as u8, n as u8]);
                i += 4;
            }
            rest = &rest[i..];
        }
        for &b in rest {
            let v = TABLE[b as usize];
            if v == INVALID {
                if b == b'=' {
                    self.acc = 0;
                    self.bits = 0;
                }
                continue;
            }
            self.acc = (self.acc << 6) | v as u32;
            self.bits += 6;
            if self.bits >= 8 {
                self.bits -= 8;
                if out.len() >= limit {
                    return Err(Overflow);
                }
                out.push((self.acc >> self.bits) as u8);
                self.acc &= (1 << self.bits) - 1;
            }
        }
        Ok(())
    }
}

/// Decodes a complete base64 string.
pub fn decode(input: &[u8], limit: usize) -> Result<Vec<u8>, Overflow> {
    let mut out = Vec::new();
    Decoder::default().feed(input, &mut out, limit)?;
    Ok(out)
}
