//! The text Pilot shares: what is asked, then each target under a line that
//! says what it is, with its text quoted. So what was found on a screen is
//! not taken for what the person wrote.
//!
//! It is made here alone, for an agent's prompt and for the clipboard, and
//! is what the review shows, letter by letter.

use unicode_segmentation::UnicodeSegmentation;

use super::reply::Ref;
use super::target::{Excerpt, Slot, Source, Target};

/// Most of an instruction, in characters.
const ASK: usize = 4_000;
/// Most of the text of one target. What is left out is said in the text.
pub const TEXT: usize = 6_000;
pub const LINES: usize = 60;

/// What is shared. Only `compose` makes one, so it has no control character
/// but line breaks and tabs.
#[derive(Clone, PartialEq, Eq)]
pub struct Payload(String);

impl Payload {
    pub fn text(&self) -> &str {
        &self.0
    }

    pub fn is_empty(&self) -> bool {
        self.0.is_empty()
    }
}

/// How long it is and no more: what a person shares is in no log.
impl std::fmt::Debug for Payload {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Payload({} bytes)", self.0.len())
    }
}

/// `ask`, and what it is about, for whoever it is copied to. It gives no
/// access to NyX.
pub fn compose<'a>(ask: &str, targets: impl Iterator<Item = (Slot, &'a Target)>) -> Payload {
    compose_with(ask, targets, &[None, None])
}

/// The same for an agent, which can point back at each target with the
/// reference `refs` has for its slot.
pub fn compose_with<'a>(ask: &str, targets: impl Iterator<Item = (Slot, &'a Target)>, refs: &[Option<Ref>; 2]) -> Payload {
    let ask = clean(ask);
    let (ask, cut) = bounded(ask.trim(), ASK, usize::MAX);
    let ask = [Some(ask.to_string()), cut].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
    let targets: Vec<(Slot, &Target)> = targets.collect();
    // How they look is for telling two elements apart, and not for one.
    let looks = targets.len() == 2 && targets.iter().all(|(_, target)| !styles(target).is_empty());
    let part = |(slot, target): (Slot, &Target)| part(slot, target, looks, refs[slot.index()].as_ref());
    let parts: Vec<String> = Some(ask).filter(|a| !a.is_empty()).into_iter().chain(targets.into_iter().map(part)).collect();
    Payload(parts.join("\n\n"))
}

/// How an element of a page looks, one `name: value` each.
fn styles(target: &Target) -> &[(String, String)] {
    if let Source::Web(anchor) = &target.source { &anchor.styles } else { &[] }
}

/// A target: what it is, its text, what is to be said of that, how it `looks`
/// when that is asked, and how to point back at it.
fn part(slot: Slot, target: &Target, looks: bool, back: Option<&Ref>) -> String {
    let label = target.head();
    let head = format!("Target {} · {}", slot.letter(), target.source.kind());
    let mut lines = vec![if label.is_empty() { head } else { format!("{head} · {label}") }];
    let (text, note) = quoted(&target.excerpt);
    lines.extend(text.lines().map(|line| format!("> {line}").trim_end().to_string()));
    // Without the mark of a quote: this is NyX's own word.
    lines.extend(note);
    if looks {
        lines.push("Computed styles:".into());
        lines.extend(styles(target).iter().map(|(name, value)| format!("> {name}: {value}")));
    }
    lines.extend(back.map(|back| format!("To highlight {} while explaining, run nyx pilot point {} \"short label\"", slot.letter(), back.as_str())));
    lines.join("\n")
}

/// The text of `excerpt` as it is shared, and what is said of it: that it
/// is not all, or why there is none.
pub fn quoted(excerpt: &Excerpt) -> (String, Option<String>) {
    if let Some(why) = excerpt.withheld {
        return (String::new(), Some(format!("[not shared: {}]", why.says())));
    }
    let text = clean(&excerpt.text);
    let (text, cut) = bounded(text.trim_end(), TEXT, LINES);
    (text.to_string(), cut.or_else(|| excerpt.cut.then(|| "[part of a longer text]".into())))
}

/// As much of `text` as may be shared, and what is said of the rest.
fn bounded(text: &str, chars: usize, lines: usize) -> (&str, Option<String>) {
    let tall = text.match_indices('\n').nth(lines.saturating_sub(1)).map_or(text.len(), |(i, _)| i);
    let mut left = chars;
    let long = text[..tall].grapheme_indices(true).find(|(_, g)| match left.checked_sub(g.chars().count()) {
        Some(rest) => {
            left = rest;
            false
        }
        None => true,
    });
    let end = long.map_or(tall, |(i, _)| i);
    let rest = text[end..].trim_start_matches('\n').chars().count();
    (&text[..end], (rest > 0).then(|| format!("[cut here: {rest} more characters are not shared]")))
}

/// `text` as it may be shared: without the escape sequences of a terminal,
/// without control characters but line breaks and tabs, and without what is
/// not seen. Nothing in it ends a bracketed paste, is read as a key, or says
/// what the person could not read.
pub fn clean(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut rest = text;
    while let Some(c) = rest.chars().next() {
        if let Some(after) = after_sequence(rest) {
            rest = after;
            continue;
        }
        rest = &rest[c.len_utf8()..];
        match c {
            '\r' if rest.starts_with('\n') => {}
            '\r' | '\u{85}' | '\u{2028}' | '\u{2029}' => out.push('\n'),
            '\n' | '\t' => out.push(c),
            c if c.is_control() || unseen(c) => {}
            c => out.push(c),
        }
    }
    out
}

/// Characters that show nothing or turn the order of what is around them:
/// the tags of plane 14 can hold whole sentences. The joiners stay, which
/// emoji and some scripts are written with.
pub(super) fn unseen(c: char) -> bool {
    matches!(c as u32, 0x200B | 0x202A..=0x202E | 0x2060..=0x206F | 0xFEFF | 0xFFF9..=0xFFFB | 0xE0000..=0xE0FFF)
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

#[cfg(test)]
mod tests;
