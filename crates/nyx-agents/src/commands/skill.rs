//! The skills of Codex, which are called with a `$` before their name. Codex 0.180.0 finds
//! one anywhere in a prompt, and only by its whole name.

use super::{is_name, nearest};

/// What stands for something else after a `$`, whatever skills there are.
const VARIABLES: [&str; 11] = ["PATH", "HOME", "USER", "SHELL", "PWD", "TMPDIR", "TEMP", "TMP", "LANG", "TERM", "XDG_CONFIG_HOME"];

/// Whether Codex takes `name` after a `$` for that of a skill. A skill can have another
/// name, and is then only found in its menu.
pub fn is_skill(name: &str) -> bool {
    let letters = name.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | ':'));
    is_name(name) && letters && !name.chars().all(|c| c.is_ascii_digit()) && !VARIABLES.iter().any(|other| other.eq_ignore_ascii_case(name))
}

/// The one of `known` that is meant by `text`, when that is no more than a part of its name
/// after a `$`. `None` for the name of one, and for what is like none, such as `$5`.
pub fn part_of_skill<'a>(text: &str, known: impl Iterator<Item = &'a str> + Clone) -> Option<&'a str> {
    let name = text.trim().strip_prefix('$').filter(|name| is_skill(name))?;
    if known.clone().any(|other| other == name) { None } else { nearest(name, known) }
}

/// Whether Codex has its menu of skills open when `text` was pasted: then Return takes what
/// is lit there, also for a whole name, and sends nothing.
pub fn ends_in_skill(text: &str) -> bool {
    text.rsplit(char::is_whitespace).next().is_some_and(|word| word.starts_with('$'))
}
