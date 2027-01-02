//! Finding a record: no index and no model, only words and files. It is simple
//! on purpose, and says why it found something.

use std::collections::BTreeSet;

use serde::Serialize;

use crate::ids::MemId;
use crate::memory::{MemState, Memory, Remembered};
use crate::nfc::nfc;
use crate::task::touches;

/// Most that are offered at once.
pub const MAX_FOUND: usize = 3;
/// With fewer points nothing is offered.
pub const LEAST: u32 = 3;

/// So common that they say nothing. Single letters are left out anyway.
const COMMON: [&str; 60] = [
    "the", "about", "an", "and", "or", "but", "not", "no", "of", "to", "in", "on", "at", "by",
    "for", "from", "with", "as", "is", "are", "was", "were", "be", "been", "it", "its", "this",
    "that", "these", "those", "we", "you", "they", "our", "us", "there", "do", "does", "did",
    "has", "have", "where", "will", "would", "should", "can", "could", "may", "must", "what",
    "when", "which", "who", "how", "why", "if", "then", "so", "than", "all",
];

#[derive(Clone, Debug, Default)]
pub struct Query<'a> {
    pub text: &'a str,
    pub files: &'a [String],
    /// Also those that were replaced. Archived ones are never offered.
    pub replaced: bool,
    /// Whose files are gone or whose wire was tripped: offered last.
    pub worn: BTreeSet<MemId>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Found<'a> {
    #[serde(skip)]
    pub record: &'a Remembered,
    pub points: u32,
    /// The words of the question and the files that led to it.
    pub by: Vec<String>,
    pub worn: bool,
}

impl Memory {
    pub fn find(&self, query: &Query<'_>) -> Vec<Found<'_>> {
        let asked = words(query.text);
        let mut found: Vec<Found<'_>> = self
            .records
            .iter()
            .filter(|r| match r.state {
                MemState::Stands | MemState::Challenged(_) => true,
                MemState::Replaced(_) => query.replaced,
                MemState::Archived => false,
            })
            .map(|r| {
                let (points, by) = points(r, &asked, query.files);
                Found { record: r, points, by, worn: query.worn.contains(&r.id) }
            })
            .filter(|f| f.points >= LEAST)
            .collect();
        found.sort_by_key(|f| (f.worn, u32::MAX - f.points, u64::MAX - f.record.at));
        found.truncate(MAX_FOUND);
        found
    }
}

fn points(r: &Remembered, asked: &[(String, String)], files: &[String]) -> (u32, Vec<String>) {
    let (mut sum, mut by) = (0, Vec::new());
    let given = stems(r.words.iter());
    let title = stems([&r.title]);
    let body = stems([&r.wording].into_iter().chain(r.rejected.iter().map(|(what, _)| what)));
    for (stem, word) in asked {
        let mut here = 0;
        for (list, worth) in [(&given, 3), (&title, 2), (&body, 1)] {
            here += if list.contains(stem) { worth } else { 0 };
        }
        if here > 0 {
            sum += here;
            by.push(word.clone());
        }
    }
    for file in files {
        let best = r.files.iter().filter(|f| touches(f, file));
        let same = |f: &String| nfc(f.trim_end_matches('/')) == nfc(file.trim_end_matches('/'));
        if let Some(worth) = best.map(|f| if same(f) { 4 } else { 2 }).max() {
            sum += worth;
            by.push(file.clone());
        }
    }
    (sum, by)
}

fn stems<'a>(texts: impl IntoIterator<Item = &'a String>) -> BTreeSet<String> {
    texts.into_iter().flat_map(|t| words(t)).map(|(stem, _)| stem).collect()
}

/// The words of a text that count, each once: what it is compared by, and how
/// it stood there.
fn words(text: &str) -> Vec<(String, String)> {
    let mut out: Vec<(String, String)> = Vec::new();
    let mut word = String::new();
    let mut small = false;
    for c in nfc(text).chars().chain([' ']) {
        // `readAll` is two words; `JSON` is one.
        if !c.is_alphanumeric() || (c.is_uppercase() && small) {
            add(&mut out, std::mem::take(&mut word));
        }
        if c.is_alphanumeric() {
            word.extend(c.to_lowercase());
        }
        small = c.is_lowercase() || c.is_numeric();
    }
    out
}

fn add(out: &mut Vec<(String, String)>, word: String) {
    if word.chars().count() < 2 || COMMON.contains(&word.as_str()) {
        return;
    }
    let stem = stem(&word).to_owned();
    if !out.iter().any(|(s, _)| *s == stem) {
        out.push((stem, word));
    }
}

/// Without `s`, `ing`, `ed`, and the `e` that these take away: so `caching`,
/// `cached` and `cache` are one.
fn stem(word: &str) -> &str {
    for end in ["ing", "ed", "es", "s", "e"] {
        if let Some(rest) = word.strip_suffix(end)
            && rest.chars().count() >= 3
            && !(end == "s" && rest.ends_with('s'))
        {
            return rest;
        }
    }
    word
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn words_are_cut_and_shortened() {
        let of = |text: &str| words(text).into_iter().map(|w| w.0).collect::<Vec<_>>();
        assert_eq!(
            of("Polling the nyx_remote::FindingsQueue"),
            ["poll", "nyx", "remot", "finding", "queu"]
        );
        assert_eq!(of("cache caches cached caching"), ["cach"]);
        assert_eq!(of("readAll JSON-RPC"), ["read", "json", "rpc"]);
        assert_eq!(of("process class"), ["process", "class"]);
        assert_eq!(of("Việt"), of("Vie\u{323}\u{302}t"));
        assert!(of("what is it, and why?").is_empty());
    }
}
