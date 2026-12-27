//! The pairing code: six characters that the Mac shows and somebody types into
//! the phone, or that the phone reads from the QR code.

use crate::sync;

/// What a code is made of. Nothing in it is easily taken for something else:
/// there is no `0` or `O`, and no `1`, `I` or `L`.
pub const ALPHABET: &str = "ABCDEFGHJKMNPQRSTUVWXYZ23456789";
/// How many characters a code has.
pub const LENGTH: usize = 6;

/// A code nobody can guess, each as likely as any other.
pub(crate) fn fresh() -> String {
    let letters = ALPHABET.as_bytes();
    // Bytes past the last whole round of the alphabet would make its first
    // letters likelier.
    let fair = 256 / letters.len() * letters.len();
    let mut code = String::with_capacity(LENGTH);
    while code.len() < LENGTH {
        let [byte] = sync::random();
        if usize::from(byte) < fair {
            code.push(char::from(letters[usize::from(byte) % letters.len()]));
        }
    }
    code
}

/// `typed` as the Mac shows it: in capitals, without the spaces and dashes
/// that people put in. `None` when it is no code, whatever the Mac shows.
pub fn normalize(typed: &str) -> Option<String> {
    let code: String = typed.chars().filter(|c| !c.is_whitespace() && *c != '-').map(|c| c.to_ascii_uppercase()).collect();
    (code.chars().count() == LENGTH && code.chars().all(|c| ALPHABET.contains(c))).then_some(code)
}
