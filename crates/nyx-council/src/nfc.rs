//! One form for a text that can be written in several: `é` as one letter or as
//! `e` and a mark. A file name on a Mac is often the second, what is typed the
//! first, and a hash must not tell them apart.

#[path = "nfc_table.rs"]
mod table;

use table::{CLASSES, PARTS};

const S: u32 = 0xAC00;
const L: u32 = 0x1100;
const V: u32 = 0x1161;
const T: u32 = 0x11A7;

fn class(c: u32) -> u8 {
    if c < 0x300 {
        return 0;
    }
    let at = CLASSES.partition_point(|(_, to, _)| *to < c);
    CLASSES.get(at).filter(|(from, ..)| *from <= c).map_or(0, |(.., class)| *class)
}

fn apart(c: u32, out: &mut Vec<u32>) {
    if (S..S + 11172).contains(&c) {
        let i = c - S;
        out.extend([L + i / 588, V + i % 588 / 28]);
        if !i.is_multiple_of(28) {
            out.push(T + i % 28);
        }
    } else if let Ok(at) = PARTS.binary_search_by_key(&c, |p| p.0) {
        let (_, first, second, _) = PARTS[at];
        apart(first, out);
        if second != 0 {
            out.push(second);
        }
    } else {
        out.push(c);
    }
}

fn together(a: u32, b: u32) -> Option<u32> {
    if (L..L + 19).contains(&a) && (V..V + 21).contains(&b) {
        return Some(S + ((a - L) * 21 + b - V) * 28);
    }
    if (S..S + 11172).contains(&a) && (a - S).is_multiple_of(28) && (T + 1..T + 28).contains(&b) {
        return Some(a + b - T);
    }
    if b < 0x300 {
        return None;
    }
    // Few letters take a mark, so this is asked seldom, and the list is short.
    PARTS.iter().find(|p| p.3 && p.1 == a && p.2 == b).map(|p| p.0)
}

/// `text` in form NFC.
pub fn nfc(text: &str) -> String {
    if text.chars().all(|c| (c as u32) < 0x300) {
        return text.to_owned();
    }
    let mut all = Vec::with_capacity(text.len());
    text.chars().for_each(|c| apart(c as u32, &mut all));
    // Marks behind a letter in the order of their classes.
    let mut from = 0;
    while from < all.len() {
        if class(all[from]) == 0 {
            from += 1;
            continue;
        }
        let to = all[from..].iter().position(|c| class(*c) == 0).map_or(all.len(), |n| from + n);
        all[from..to].sort_by_key(|c| class(*c));
        from = to;
    }
    let mut out: Vec<u32> = Vec::with_capacity(all.len());
    let mut letter: Option<usize> = None;
    let mut last = 0;
    for c in all {
        let k = class(c);
        if let Some(at) = letter {
            let free = at + 1 == out.len() || (last != 0 && last < k);
            if free && let Some(one) = together(out[at], c) {
                out[at] = one;
                continue;
            }
        }
        if k == 0 {
            letter = Some(out.len());
        }
        last = k;
        out.push(c);
    }
    out.into_iter().filter_map(char::from_u32).collect()
}

#[cfg(test)]
mod tests {
    use super::nfc;

    #[test]
    fn a_letter_with_marks_is_one_letter() {
        assert_eq!(nfc("e\u{301}"), "é");
        assert_eq!(nfc("tie\u{302}\u{301}ng Vie\u{323}\u{302}t"), "tiếng Việt");
        // The marks in the other order are the same letter.
        assert_eq!(nfc("e\u{302}\u{323}"), nfc("e\u{323}\u{302}"));
        assert_eq!(nfc("\u{1112}\u{1161}\u{11ab}"), "한");
        assert_eq!(nfc("plain"), "plain");
    }

    #[test]
    fn what_is_in_this_form_stays() {
        for text in ["é", "Việt Nam", "한글", "日本語", "a\u{338}", "\u{1F600}"] {
            assert_eq!(nfc(text), text);
            assert_eq!(nfc(&nfc(text)), nfc(text));
        }
        // Never put together again, by the standard.
        assert_eq!(nfc("\u{958}"), "\u{915}\u{93c}");
        // The Kelvin sign is a K.
        assert_eq!(nfc("\u{212a}"), "K");
    }
}
