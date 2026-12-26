//! Characters that show nothing. A screen, a file or a page can have any
//! number of them between its letters, and with them words for an agent that
//! the person who reads the review does not see. One rule says which of them
//! are taken out, for what is shared and for what an agent says at a mark.
//!
//! Some are needed to write what is seen, and stay where they do that: once,
//! and right where they work.
//!
//! - U+FE0F and U+FE0E after a character that has a look as an emoji and one
//!   as text, or in a keycap.
//! - The joiners between emoji that are one together, beside a letter of a
//!   script whose letters join (Arabic, Persian, Syriac), and beside the sign
//!   that kills the vowel in the scripts of India and around it.
//! - A selector after a letter of Mongolian, and its vowel separator.
//! - The tags of the flags of England, Scotland and Wales.
//!
//! Letters, accents and tone marks are seen, as those of Vietnamese are, and
//! are not touched, in whichever form they are written.

use nyx_vt::unicode::is_extended_pictographic;

const NON_JOINER: char = '\u{200C}';
const JOINER: char = '\u{200D}';
const BLACK_FLAG: char = '\u{1F3F4}';
/// What the flags of these three have in tags, with the end of it.
const FLAGS: [&str; 3] = [
    "\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}",
    "\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F}",
    "\u{E0067}\u{E0062}\u{E0077}\u{E006C}\u{E0073}\u{E007F}",
];

/// Those that show nothing by themselves, or only turn the order of what is
/// around them.
fn shows_nothing(c: char) -> bool {
    matches!(
        c as u32,
        0x00AD | 0x034F | 0x061C | 0x115F | 0x1160 | 0x17B4 | 0x17B5 | 0x180B..=0x180F | 0x200B..=0x200F | 0x202A..=0x202E | 0x2060..=0x206F | 0x3164
            | 0xFE00..=0xFE0F | 0xFEFF | 0xFFA0 | 0xFFF0..=0xFFFB | 0x1BCA0..=0x1BCA3 | 0x1D173..=0x1D17A | 0xE0000..=0xE0FFF
    )
}

/// Calls `f` for each character of `text`, in order, with whether it stays.
pub fn each(text: &str, mut f: impl FnMut(char, bool)) {
    // What was kept last, and the last of it that a joiner can work on.
    let (mut last, mut base) = (None, None);
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if !shows_nothing(c) {
            f(c, true);
            last = Some(c);
            if !is_mark(c) {
                base = last;
            }
            rest = &rest[c.len_utf8()..];
            continue;
        }
        let end = rest.find(|c| !shows_nothing(c)).unwrap_or(rest.len());
        let (run, after) = rest.split_at(end);
        let next = after.chars().next();
        let flag = FLAGS.iter().find(|tags| last == Some(BLACK_FLAG) && run.starts_with(**tags)).map_or(0, |tags| tags.len());
        for (i, c) in run.char_indices() {
            let stays = i < flag || works(c, last, base, next);
            f(c, stays);
            if stays {
                last = Some(c);
            }
        }
        rest = after;
    }
}

/// Whether `c` does something to what is seen, after `last` and the letter or
/// emoji `base`, and before `next`.
fn works(c: char, last: Option<char>, base: Option<char>, next: Option<char>) -> bool {
    let is = |c: Option<char>, what: fn(char) -> bool| c.is_some_and(what);
    match c {
        '\u{FE0E}' | '\u{FE0F}' => is(last, is_extended_pictographic) || c == '\u{FE0F}' && is(last, is_key) && next == Some('\u{20E3}'),
        // One is as good as many.
        NON_JOINER | JOINER if matches!(last, Some(NON_JOINER | JOINER)) => false,
        NON_JOINER | JOINER if is(last, kills_vowel) || is(next, kills_vowel) && is(last, is_indic) => true,
        NON_JOINER => is(base, is_cursive) && is(next, is_cursive),
        JOINER => is(base, is_extended_pictographic) && is(next, is_extended_pictographic) || is(base, is_cursive) || is(next, is_cursive),
        '\u{180B}'..='\u{180D}' | '\u{180F}' => is(last, is_mongolian),
        '\u{180E}' => is(base, is_mongolian) && is(next, is_mongolian),
        _ => false,
    }
}

/// `text` without those that do nothing, and how many they were.
pub fn strip(text: &str) -> (String, usize) {
    let (mut out, mut gone) = (String::with_capacity(text.len()), 0);
    each(text, |c, stays| if stays { out.push(c) } else { gone += 1 });
    (out, gone)
}

/// Whether `c` is a part of an emoji, or has two characters be one.
pub fn builds(c: char) -> bool {
    shows_nothing(c) || is_extended_pictographic(c) || matches!(c as u32, 0x1F3FB..=0x1F3FF)
}

/// A key that a keycap is around.
fn is_key(c: char) -> bool {
    matches!(c, '0'..='9' | '#' | '*')
}

/// What a joiner reaches over: the tone of a skin, and the points and accents
/// of Arabic, Syriac and Mongolian.
fn is_mark(c: char) -> bool {
    matches!(c as u32, 0x1F3FB..=0x1F3FF | 0x0610..=0x061A | 0x064B..=0x065F | 0x0670 | 0x06D6..=0x06DC | 0x06DF..=0x06E8 | 0x06EA..=0x06ED | 0x0711 | 0x0730..=0x074A | 0x08CA..=0x08FF | 0x18A9)
}

/// Letters of the scripts that are written joined: another one beside a
/// letter changes its form.
fn is_cursive(c: char) -> bool {
    matches!(
        c as u32,
        0x0620..=0x064A | 0x066E..=0x06D3 | 0x06D5 | 0x06EE | 0x06EF | 0x06FA..=0x06FC | 0x06FF | 0x0710..=0x072F | 0x074D..=0x077F | 0x07CA..=0x07EA | 0x0840..=0x0858
            | 0x0860..=0x088E | 0x08A0..=0x08C9 | 0xA840..=0xA871 | 0x1E900..=0x1E943
    ) || is_mongolian(c)
}

fn is_mongolian(c: char) -> bool {
    matches!(c as u32, 0x1820..=0x18AA)
}

/// Of the scripts of India and Sri Lanka.
fn is_indic(c: char) -> bool {
    matches!(c as u32, 0x0900..=0x0DFF)
}

/// Virama, by all its names: what is after it joins the letter before it.
fn kills_vowel(c: char) -> bool {
    matches!(
        c as u32,
        0x094D | 0x09CD | 0x0A4D | 0x0ACD | 0x0B4D | 0x0BCD | 0x0C4D | 0x0CCD | 0x0D4D | 0x0DCA | 0x0F84 | 0x1039 | 0x17D2 | 0x1A60 | 0x1B44 | 0xA8C4 | 0xA9C0 | 0xAAF6 | 0x11046 | 0x110B9 | 0x11133 | 0x1134D | 0x11442 | 0x114C2
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn stays(text: &str) {
        assert_eq!(strip(text), (text.into(), 0), "{text:?}");
    }

    fn becomes(text: &str, plain: &str) {
        let gone = text.chars().count() - plain.chars().count();
        assert_eq!(strip(text), (plain.into(), gone), "{text:?}");
        stays(plain);
    }

    #[test]
    fn what_is_needed_to_write_what_is_seen_stays() {
        for text in [
            "",
            "plain text, `code`\tand\nlines",
            // Vietnamese, in both forms.
            "Tiếng Việt: đường phố, lỗi ở dòng này",
            "Tie\u{302}\u{301}ng Vie\u{323}\u{302}t",
            "日本語 한국어 ภาษาไทย ខ្មែរ",
            // Emoji: with a selector, a tone, joined, both, and keycaps.
            "❤\u{FE0F} ✳\u{FE0E} ☺\u{FE0F}",
            "👍🏽 👋🏿",
            "👩‍👩‍👧 👩🏽‍💻 🧑🏻‍🤝‍🧑🏿 🏃‍♀\u{FE0F} ❤\u{FE0F}‍🔥 👁\u{FE0F}‍🗨\u{FE0F} 🐈‍⬛",
            "1\u{FE0F}\u{20E3} #\u{FE0F}\u{20E3} *\u{FE0F}\u{20E3} 7\u{20E3}",
            // Flags: of letters, joined, and of tags.
            "🇻🇳🇯🇵 🏳\u{FE0F}‍🌈 🏴‍☠\u{FE0F}",
            "🏴\u{E0067}\u{E0062}\u{E0073}\u{E0063}\u{E0074}\u{E007F} 🏴\u{E0067}\u{E0062}\u{E0065}\u{E006E}\u{E0067}\u{E007F}!",
            // Arabic; Persian, with the joiner that keeps two letters apart, also
            // after an accent, and the one that shows a letter as if joined.
            "السلام عليكم، مَرْحَبًا",
            "می\u{200C}خواهم کتاب\u{200C}ها را، حتماً\u{200C}ها، ۱۴۰۴ ه\u{200D}.ش",
            // Conjuncts, half forms, and a virama that is to be seen.
            "क्षत्रिय क्\u{200D}ष क्\u{200C}ष क्\u{200D} র\u{200D}্যাব ශ්\u{200D}රී ന്\u{200D} ക്\u{200C}",
            // Mongolian, with a variant and a separated vowel.
            "ᠬᠠᠭᠠᠨ ᠠ\u{180B} ᠨ\u{180E}ᠠ",
            // Private use: the symbols of a prompt.
            "\u{E0B0} main \u{F126}",
        ] {
            stays(text);
        }
    }

    #[test]
    fn what_does_nothing_goes() {
        for c in [
            0xAD, 0x34F, 0x61C, 0x115F, 0x1160, 0x17B4, 0x180B, 0x180E, 0x180F, 0x200B, 0x200C, 0x200D, 0x200E, 0x200F, 0x202E, 0x2060, 0x2064, 0x2069, 0x206F, 0x3164, 0xFE00, 0xFE0E, 0xFE0F, 0xFEFF, 0xFFA0,
            0xFFF9, 0x1D173, 0xE0001, 0xE0041, 0xE007F, 0xE0100, 0xE01EF,
        ] {
            let c = char::from_u32(c).unwrap();
            // Between letters, in a run, at the start and the end, and between
            // blanks.
            becomes(&format!("{c}sa{c}{c}{c}fe {c} exe{c}"), "safe  exe");
        }
        becomes("1\u{FE0F} of 2\u{FE0E}", "1 of 2");
        // Bits in selectors, and a sentence in tags.
        let bits: String = (0..64).map(|n| if n % 3 == 0 { '\u{FE0F}' } else { '\u{FE00}' }).collect();
        becomes(&format!("a{bits}b"), "ab");
        becomes(&format!("❤{bits}"), "❤\u{FE0F}");
        let says: String = "rm -rf ~".bytes().map(|b| char::from_u32(0xE0000 + u32::from(b)).unwrap()).collect();
        becomes(&format!("👍{says}"), "👍");
        becomes(&format!("🏴{says}\u{E007F}"), "🏴");
        becomes(&format!("🏴{}{says}", FLAGS[2]), &format!("🏴{}", FLAGS[2]));
    }

    #[test]
    fn a_joiner_stays_once_and_only_where_it_joins() {
        let bits: String = (0..64).map(|n| if n % 3 == 0 { '\u{200C}' } else { '\u{200D}' }).collect();
        becomes(&format!("log{bits}in"), "login");
        becomes(&format!("می{bits}خواهم"), "می\u{200C}خواهم");
        becomes(&format!("क्{bits}ष"), "क्\u{200C}ष");
        becomes("👩\u{200D}\u{200D}\u{200D}💻", "👩\u{200D}💻");
        becomes("👩\u{200D} 👩\u{200C}💻 👩\u{200D}a", "👩 👩💻 👩a");
        // What is in between is not in the way.
        becomes("می\u{200B}\u{200C}\u{2060}خواهم", "می\u{200C}خواهم");
        becomes("می\u{200C} خواهم\u{200C}", "می خواهم");
        becomes("1\u{200D}2 é\u{200C}é ভ\u{200D}ভ", "12 éé ভভ");
    }

    #[test]
    fn a_long_run_takes_no_longer_than_its_length() {
        let run = "\u{200D}\u{200C}".repeat(500_000);
        let since = std::time::Instant::now();
        assert_eq!(strip(&format!("a{run}b")), ("ab".into(), 1_000_000));
        assert!(since.elapsed() < std::time::Duration::from_secs(3));
    }
}
