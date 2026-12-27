//! The text Pilot shares: what is asked, then each target under a line that
//! says what it is, with its text quoted. So what was found on a screen is
//! not taken for what the person wrote.
//!
//! It is made here alone, for an agent's prompt and for the clipboard, and
//! is what the review shows, letter by letter.

use unicode_segmentation::UnicodeSegmentation;

pub use super::clean::{clean, cleaned, line};
use super::reply::Ref;
use super::target::{Excerpt, Slot, Source, Target};
#[cfg(test)]
use super::unseen;

/// Most of an instruction, in characters.
const ASK: usize = 4_000;
/// Most of the text of one target. What is left out is said in the text.
pub const TEXT: usize = 6_000;
pub const LINES: usize = 60;

/// What is shared. `compose_all` makes one of a draft, and `plain` of what was
/// written on a phone: so it has no control character but line breaks and tabs.
#[derive(Clone, PartialEq, Eq)]
pub struct Payload(String);

impl Payload {
    /// `text` alone, for an agent that asked something.
    pub fn plain(text: &str) -> Self {
        Self(clean(text))
    }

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
#[cfg(test)]
pub fn compose<'a>(ask: &str, targets: impl Iterator<Item = (Slot, &'a Target)>) -> Payload {
    compose_all(ask, "", targets, &[None, None])
}

/// The same with a `request` to repair findings, which is NyX's own word and
/// quotes what is not, for an agent that can point back at each target with
/// the reference `refs` has for its slot.
pub fn compose_all<'a>(ask: &str, request: &str, targets: impl Iterator<Item = (Slot, &'a Target)>, refs: &[Option<Ref>; 2]) -> Payload {
    let ask = clean(ask);
    let (ask, cut) = bounded(ask.trim(), ASK, usize::MAX);
    let ask = [Some(ask.to_string()), cut].into_iter().flatten().filter(|s| !s.is_empty()).collect::<Vec<_>>().join("\n");
    let targets: Vec<(Slot, &Target)> = targets.collect();
    // How they look is for telling two elements apart, and not for one.
    let looks = targets.len() == 2 && targets.iter().all(|(_, target)| !styles(target).is_empty());
    let part = |(slot, target): (Slot, &Target)| part(slot, target, looks, refs[slot.index()].as_ref());
    let parts: Vec<String> = [ask, request.trim().to_string()].into_iter().filter(|a| !a.is_empty()).chain(targets.into_iter().map(part)).collect();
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
/// is not all, that there was more in it than is seen, or why there is none.
pub fn quoted(excerpt: &Excerpt) -> (String, Option<String>) {
    if let Some(why) = excerpt.withheld {
        return (String::new(), Some(format!("[not shared: {}]", why.says())));
    }
    let (text, unseen) = cleaned(&excerpt.text);
    let (text, cut) = bounded(text.trim_end(), TEXT, LINES);
    let cut = cut.or_else(|| excerpt.cut.then(|| "[part of a longer text]".into()));
    let unseen = match excerpt.unseen + unseen {
        0 => None,
        1 => Some("[left out: 1 character that shows nothing]".into()),
        n => Some(format!("[left out: {n} characters that show nothing]")),
    };
    let notes: Vec<String> = cut.into_iter().chain(unseen).collect();
    (text.to_string(), (!notes.is_empty()).then(|| notes.join(" ")))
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

/// `text` as it may be shared, with what is said of the rest when it has more
/// than `most` characters.
pub fn whole(text: &str, most: usize) -> String {
    let text = clean(text);
    let (text, cut) = bounded(text.trim(), most, usize::MAX);
    cut.map_or_else(|| text.into(), |cut| format!("{text}\n{cut}"))
}

/// `text` as it may be shared, in one line with no more than `most` characters.
pub fn short_line(text: &str, most: usize) -> String {
    bounded(&line(text), most, 1).0.trim_end().into()
}

#[cfg(test)]
mod tests;
