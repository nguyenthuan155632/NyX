//! Takes secrets out of a text. A text can have one in the form of an address, of
//! JSON or of a page, and who wrote it chose which letters to write so: a browser
//! leaves some in `P%40ssw0rd!` that others do not. So each letter is known in all
//! its forms, whichever the ones beside it have.

use std::collections::BTreeMap;
use std::ops::Range;

/// `text` with `mark` in the place of each of `secrets`. `any_case`: in small or
/// capital letters.
pub fn out(text: &str, secrets: impl Iterator<Item = String>, any_case: bool, mark: &str) -> String {
    over(text, secrets.flat_map(|secret| find(text, &secret, any_case)).collect(), mark)
}

/// `text` with `mark` over each place that was `found`, in any order.
pub fn over(text: &str, mut found: Vec<Range<usize>>, mark: &str) -> String {
    found.sort_by_key(|at| at.start);
    let (mut out, mut told) = (String::with_capacity(text.len()), 0);
    let mut found = found.into_iter().peekable();
    while let Some(mut gone) = found.next() {
        // One can begin with another or go over into it, and what is left of that
        // would stay.
        while let Some(next) = found.next_if(|next| next.start < gone.end) {
            gone.end = gone.end.max(next.end);
        }
        out.extend([&text[told..gone.start], mark]);
        told = gone.end;
    }
    out + &text[told..]
}

/// Where `secret` is in `text`. All places are followed at once in one way through
/// the text, so that no text takes long, whatever is nearly the secret in it.
pub fn find(text: &str, secret: &str, any_case: bool) -> Vec<Range<usize>> {
    let secret: Vec<char> = secret.chars().collect();
    if secret.is_empty() {
        return Vec::new();
    }
    let same = |a: char, b: char| a == b || (any_case && a.to_lowercase().eq(b.to_lowercase()));
    let mut found = Vec::new();
    // By where they go on, those that are begun: how many letters of each are there,
    // and where it began.
    let mut begun: BTreeMap<usize, Vec<(usize, usize)>> = BTreeMap::new();
    for at in text.char_indices().map(|(at, _)| at).chain([text.len()]) {
        let mut here = begun.remove(&at).unwrap_or_default();
        // Two ways can lead here. Of these the one that began first counts.
        here.sort();
        here.dedup_by_key(|(letters, _)| *letters);
        if let Some((_, from)) = here.pop_if(|(letters, _)| *letters == secret.len()) {
            found.push(from..at);
        }
        readings(text, at, |letter, end| {
            let on = here.iter().copied().chain([(0, at)]).filter(|&(letters, _)| same(letter, secret[letters]));
            let mut on: Vec<_> = on.map(|(letters, from)| (letters + 1, from)).collect();
            if !on.is_empty() {
                begun.entry(end).or_default().append(&mut on);
            }
        });
    }
    found
}

/// Each letter that `text` may have at `at`, and where it ends: the one that is
/// there, and the one that this stands for.
fn readings(text: &str, at: usize, mut is: impl FnMut(char, usize)) {
    let text = &text[at..];
    let Some(letter) = text.chars().next() else { return };
    is(letter, at + letter.len_utf8());
    match letter {
        '+' => is(' ', at + 1),
        '%' => of_address(text, |letter, len| is(letter, at + len)),
        '\\' => _ = of_json(text).map(|(letter, len)| is(letter, at + len)),
        '&' => _ = of_page(text).map(|(letter, len)| is(letter, at + len)),
        _ => {}
    }
}

/// `%40`, or `%C3%A9` for a letter of several bytes. An address that is a part of
/// another has `%2540`, and `%2B` for a space.
fn of_address(text: &str, mut is: impl FnMut(char, usize)) {
    let bytes = text.as_bytes();
    let (mut letter, mut len, mut at) = ([0u8; 4], 0, 0);
    while len < letter.len() && bytes.get(at) == Some(&b'%') {
        at += 1;
        letter[len] = loop {
            let Some(byte) = bytes.get(at..at + 2).and_then(hex) else { return };
            at += 2;
            if byte != u32::from(b'%') {
                break byte as u8;
            }
            if len == 0 {
                is('%', at);
            }
        };
        len += 1;
        if let Some(letter) = std::str::from_utf8(&letter[..len]).ok().and_then(|letter| letter.chars().next()) {
            is(letter, at);
            if letter == '+' {
                is(' ', at);
            }
            return;
        }
    }
}

/// `\"`, or `\u0040`: twice that for a letter that takes two of them.
fn of_json(text: &str) -> Option<(char, usize)> {
    let next = text[1..].chars().next()?;
    if next != 'u' {
        return next.is_ascii_punctuation().then_some((next, 2));
    }
    let unit = |at: usize| text.as_bytes().get(at..at + 6)?.strip_prefix(b"\\u").and_then(hex);
    let first = unit(0)?;
    if let Some(letter) = char::from_u32(first) {
        return Some((letter, 6));
    }
    let both = [first, unit(6)?].map(|unit| unit as u16);
    char::decode_utf16(both).next()?.ok().map(|letter| (letter, 12))
}

/// `&amp;`, `&#64;` or `&#x40;`.
fn of_page(text: &str) -> Option<(char, usize)> {
    let end = text.bytes().take(10).position(|b| b == b';')?;
    let letter = match &text[1..end] {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        name => {
            let number = name.strip_prefix('#')?;
            let number = number.strip_prefix(['x', 'X']).map_or_else(|| number.parse().ok(), |digits| hex(digits.as_bytes()))?;
            char::from_u32(number)?
        }
    };
    Some((letter, end + 1))
}

/// The number that up to 8 `digits` are.
fn hex(digits: &[u8]) -> Option<u32> {
    digits.iter().try_fold(0, |number, &digit| Some(number << 4 | char::from(digit).to_digit(16)?))
}

#[cfg(test)]
mod tests {
    use std::time::{Duration, Instant};

    use super::*;

    fn without(text: &str, secrets: &[&str]) -> String {
        out(text, secrets.iter().map(|s| s.to_string()), false, "•••")
    }

    #[test]
    fn a_secret_is_found_whichever_of_its_letters_an_address_writes_otherwise() {
        for (secret, written) in [
            ("P@ssw0rd!", &["P@ssw0rd!", "P%40ssw0rd!", "P%40ssw0rd%21", "%50%40%73%73%77%30%72%64%21"][..]),
            ("P@ss~123", &["P%40ss~123", "P%40ss%7E123", "P%40ss%7e123"]),
            ("P@ss*123", &["P%40ss*123", "P%40ss%2A123"]),
            ("my pass!", &["my pass!", "my%20pass!", "my+pass!", "my+pass%21"]),
            ("a/b+c9", &["a/b+c9", "a%2fb%2bc9", "a%2Fb%2Bc9", "a/b%2Bc9"]),
            ("a b&c?", &["a+b%26c%3F", "a%20b%26c%3F", "a%20b&c?"]),
            ("señal 9", &["señal 9", "se%C3%B1al%209", "se%c3%b1al+9"]),
            ("50%25off", &["50%25off", "50%2525off"]),
            // In an address that is a part of another.
            ("P@ss 1/2", &["P%2540ss%2B1%252F2", "P%2540ss%25201%252f2"]),
        ] {
            for written in written {
                let url = format!("http://a.test/?k={written}&next=1");
                assert_eq!(without(&url, &[secret]), "http://a.test/?k=•••&next=1", "{secret} in {url}");
            }
        }
    }

    #[test]
    fn a_secret_is_found_as_json_and_a_page_have_it() {
        for (secret, written) in [
            ("a\"b\\c/9", &[r#"a\"b\\c/9"#, r#"a\"b\\c\/9"#, "a&quot;b\\c/9", "a&#34;b&#92;c&#x2F;9"][..]),
            ("<é&'9😀", &[r"\u003cé\u0026'9😀", r"\u003C\u00e9&\u00279\ud83d\ude00", "&lt;é&amp;&#39;9😀", "&lt;&#233;&amp;&apos;9&#x1F600;"]),
        ] {
            for written in written {
                assert_eq!(without(&format!("“{written}”"), &[secret]), "“•••”", "{secret} in {written}");
            }
        }
    }

    #[test]
    fn what_is_not_the_secret_stays() {
        for text in ["", "P%40ssw0rd", "P%4ssw0rd!", "P%40", "P%", "P@ssw0rd%", "p@ssw0rd!", "P\\u004", "P\\", "P&#64", "P&;", "P&#x110000;ssw0rd!", "P%C3%28", "P%ff%ff%ff%ff%ff", "日本%"] {
            assert_eq!(without(text, &["P@ssw0rd!"]), text);
        }
        assert_eq!(without("a word", &[""]), "a word");
    }

    #[test]
    fn nothing_is_left_of_secrets_that_go_over_into_each_other() {
        assert_eq!(without("say abcdefgh, abcd and efgh", &["abcd", "cdefgh"]), "say •••, ••• and efgh");
        assert_eq!(without("ababab.", &["abab"]), "•••.");
        assert_eq!(without("abcdefgh", &["abcd", "efgh"]), "••••••");
        assert_eq!(out("Tok-1%4A, tok-1j", ["TOK-1J".to_string()].into_iter(), true, "•••"), "•••, •••");
    }

    /// Each place of the text can begin the secret, and most of it is there.
    #[test]
    fn a_long_text_that_is_nearly_the_secret_takes_no_longer_than_its_length() {
        let begun = Instant::now();
        for letter in ["a", "\\", "%25", "%"] {
            let text = letter.repeat(64 * 1024 / letter.len());
            let secret = format!("{}b", letter[..1].repeat(20));
            assert_eq!(without(&text, &[&secret]), text);
            assert!(without(&format!("{text}b"), &[&secret]).ends_with("•••"));
        }
        assert!(begun.elapsed() < Duration::from_secs(20), "{:?}", begun.elapsed());
    }
}
