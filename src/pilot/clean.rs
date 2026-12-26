//! Text without what must not go to an agent, or come from one: one rule for
//! what is shared and for what is said at a mark.

use super::unseen;

/// `text` as it may be shared: without the escape sequences of a terminal,
/// without control characters but line breaks and tabs, and without what is
/// not seen (see `unseen`). Nothing in it ends a bracketed paste, is read as a
/// key, or says what the person could not read.
pub fn clean(text: &str) -> String {
    cleaned(text).0
}

/// The same, and how many characters are not in it.
pub fn cleaned(text: &str) -> (String, usize) {
    let mut out = String::with_capacity(text.len());
    let mut gone = 0;
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some(after) = after_sequence(rest) {
            gone += rest[..rest.len() - after.len()].chars().count();
            rest = after;
            continue;
        }
        rest = &rest[c.len_utf8()..];
        match c {
            '\r' if rest.starts_with('\n') => {}
            '\r' | '\u{85}' | '\u{2028}' | '\u{2029}' => out.push('\n'),
            '\n' | '\t' => out.push(c),
            // Braille without a dot is a blank like any other.
            '\u{2800}' => out.push(' '),
            c if c.is_control() => gone += 1,
            c => out.push(c),
        }
    }
    let (out, unseen) = unseen::strip(&out);
    (out, gone + unseen)
}

/// `text` as it may be shared, in one line.
pub fn line(text: &str) -> String {
    clean(text).split_whitespace().collect::<Vec<_>>().join(" ")
}

/// What follows the escape sequence `text` starts with; `None` when it
/// starts with none.
fn after_sequence(text: &str) -> Option<&str> {
    let mut chars = text.chars();
    let one = |set: std::ops::RangeInclusive<char>| move |c: char| set.contains(&c);
    let kind = match chars.next()? {
        '\u{1b}' => {
            let rest = chars.as_str();
            match chars.next() {
                Some(c @ ('[' | ']' | 'P' | 'X' | '^' | '_')) => c,
                Some(' '..='~') => {
                    let last = rest.trim_start_matches(one(' '..='/'));
                    return Some(last.strip_prefix(one('0'..='~')).unwrap_or(last));
                }
                _ => return Some(rest),
            }
        }
        '\u{9b}' => '[',
        '\u{90}' | '\u{98}' | '\u{9d}'..='\u{9f}' => ']',
        _ => return None,
    };
    let rest = chars.as_str();
    if kind == '[' {
        let last = rest.trim_start_matches(one(' '..='?'));
        return Some(last.strip_prefix(one('@'..='~')).unwrap_or(last));
    }
    // A string, such as a title. Without an end on its line only its start
    // goes: the text after it is not lost.
    let end = rest.find(['\u{7}', '\u{9c}', '\u{1b}', '\n']).filter(|&i| !rest[i..].starts_with('\n'));
    Some(end.map_or(rest, |i| rest[i..].strip_prefix("\u{1b}\\").unwrap_or(rest[i..].trim_start_matches(['\u{7}', '\u{9c}']))))
}
