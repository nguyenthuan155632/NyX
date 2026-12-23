//! Base64 as the browser writes it: one whole, padded, standard string.
//!
//! nyx-images has a decoder too, for payloads that arrive in pieces, but it
//! comes with the terminal emulator that crate is built on.

use crate::error::{Error, Result};

/// Set in a table entry whose byte is not in the alphabet.
const INVALID: u32 = 1 << 31;

/// For each place in a group of four, every byte's bits already shifted to
/// where they belong in the 24-bit group.
static TABLES: [[u32; 256]; 4] = [table(18), table(12), table(6), table(0)];

const fn table(shift: u32) -> [u32; 256] {
    let alphabet = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut t = [INVALID; 256];
    let mut i = 0;
    while i < 64 {
        t[alphabet[i] as usize] = (i as u32) << shift;
        i += 1;
    }
    t
}

/// Replaces `out` with the decoded bytes, keeping its allocation.
pub fn decode(text: &[u8], out: &mut Vec<u8>) -> Result<()> {
    let bad = || Error::Bad("base64".into());
    let (groups, rest) = text.as_chunks::<4>();
    if !rest.is_empty() {
        return Err(bad());
    }
    let Some((last, groups)) = groups.split_last() else {
        out.clear();
        return Ok(());
    };
    out.resize(groups.len() * 3, 0);
    let mut seen = 0;
    for (g, o) in groups.iter().zip(out.as_chunks_mut::<3>().0) {
        let n = TABLES[0][g[0] as usize]
            | TABLES[1][g[1] as usize]
            | TABLES[2][g[2] as usize]
            | TABLES[3][g[3] as usize];
        seen |= n;
        let [_, a, b, c] = n.to_be_bytes();
        *o = [a, b, c];
    }
    let padding = last.iter().rev().take_while(|&&b| b == b'=').count();
    if padding > 2 {
        return Err(bad());
    }
    let mut n = 0;
    for (table, &b) in TABLES.iter().zip(&last[..4 - padding]) {
        n |= table[b as usize];
    }
    if (seen | n) & INVALID != 0 {
        return Err(bad());
    }
    out.extend_from_slice(&n.to_be_bytes()[1..4 - padding]);
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn dec(text: &str) -> Result<Vec<u8>> {
        let mut out = vec![9; 5];
        decode(text.as_bytes(), &mut out).map(|()| out)
    }

    #[test]
    fn known_strings() {
        for (text, want) in [
            ("", ""),
            ("Zg==", "f"),
            ("Zm8=", "fo"),
            ("Zm9v", "foo"),
            ("Zm9vYg==", "foob"),
            ("Zm9vYmFy", "foobar"),
        ] {
            assert_eq!(dec(text).unwrap(), want.as_bytes());
        }
        assert_eq!(dec("+/+/").unwrap(), [0xfb, 0xff, 0xbf]);
    }

    #[test]
    fn damaged_strings_are_errors() {
        for text in ["Zg", "Z===", "====", "Zm9*", "Zm=v", "Z*9vZm9v"] {
            assert!(dec(text).is_err(), "{text}");
        }
    }
}
