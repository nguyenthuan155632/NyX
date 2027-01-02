//! What a text, a path or a command may be.

use std::collections::BTreeSet;

use serde::Serialize;
use serde_json::Value;

use crate::evidence::Watch;
use crate::ids::SeatId;
use crate::limits::{MAX_LIST, MAX_PATH, MAX_SHORT, MAX_TITLE, QUOTE};
use crate::notice::{is_hidden, is_path};
use crate::refusal::{Code, Refusal, no};
use crate::state::State;
use crate::task::Check;

/// A text that has to be there and not too long.
pub(crate) fn text(what: &str, text: &str, max: usize) -> Result<(), Refusal> {
    if text.trim().is_empty() {
        return no(Code::WrongUse, format!("The {what} is empty."));
    }
    short(what, text, max)
}

/// A text that may be empty.
pub(crate) fn short(what: &str, text: &str, max: usize) -> Result<(), Refusal> {
    // A character is at least one byte, so most are done without counting.
    if text.len() > max && text.chars().count() > max {
        return no(Code::TooLarge, format!("The {what} has more than {max} characters."));
    }
    Ok(())
}

pub(crate) fn title(title: &str) -> Result<(), Refusal> {
    text("title", title, MAX_TITLE)?;
    if title.contains('\n') {
        return no(Code::WrongUse, "A title is one line.");
    }
    Ok(())
}

pub(crate) fn path(path: &str) -> Result<(), Refusal> {
    if is_path(path.trim_end_matches('/')) {
        return Ok(());
    }
    no(
        Code::WrongUse,
        format!(
            "A path is one inside the repository, without `..` and with at most {MAX_PATH} \
             characters."
        ),
    )
}

pub(crate) fn check(check: &Check) -> Result<(), Refusal> {
    if check.command.is_empty() || check.command[0].trim().is_empty() {
        return no(Code::WrongUse, "A check is a command.");
    }
    let words = check.command.iter().map(|w| w.chars().count() + 1).sum::<usize>();
    if words > 1000 || check.command.iter().any(|w| w.chars().any(char::is_control)) {
        return no(Code::WrongUse, "A command is one line of at most 1000 characters.");
    }
    if check.folder.is_empty() { Ok(()) } else { path(&check.folder) }
}

/// What trips a wire: words of a command, a finding, or files.
pub(crate) fn watch(watch: &Watch) -> Result<(), Refusal> {
    match watch {
        Watch::Command { contains } => text("command of a wire", contains, MAX_SHORT),
        Watch::Finding(id) => text("finding of a wire", id, MAX_TITLE),
        Watch::Files(files) if files.is_empty() || files.len() > MAX_LIST => {
            no(Code::WrongUse, format!("A wire watches 1 to {MAX_LIST} files."))
        }
        Watch::Files(files) => files.iter().try_for_each(|f| path(f)),
    }
}

/// Names of what something was made of.
pub(crate) fn parents(names: &[String]) -> Result<(), Refusal> {
    if names.len() > MAX_LIST {
        return no(Code::TooLarge, "That is made of too many things.");
    }
    names.iter().try_for_each(|n| title(n))
}

/// Takes out what a text has no use for: control characters and those that turn
/// its direction. In every text of a message, wherever it stands.
pub fn clean(value: &mut Value) {
    match value {
        Value::String(text) => {
            let bad = |c: char| (c.is_control() && c != '\n' && c != '\t') || is_hidden(c);
            if text.chars().any(bad) {
                text.retain(|c| !bad(c));
            }
        }
        Value::Array(all) => all.iter_mut().for_each(clean),
        Value::Object(map) => map.values_mut().for_each(clean),
        _ => {}
    }
}

fn words(text: &str) -> Vec<String> {
    text.split(|c: char| !c.is_alphanumeric())
        .filter(|w| !w.is_empty())
        .map(str::to_lowercase)
        .collect()
}

/// If anything in `thing` has eight words in a row of what the person said to
/// `seat` alone. What the person gave to all since is free.
pub(crate) fn quotes<'a>(
    states: impl Iterator<Item = &'a State>,
    seat: SeatId,
    thing: &impl Serialize,
) -> bool {
    let mut private = BTreeSet::new();
    let mut free = BTreeSet::new();
    for note in states.flat_map(|s| &s.notes).filter(|n| n.seat == seat && !n.asks) {
        let text = words(note.text.as_deref().unwrap_or(""));
        private.extend(text.windows(QUOTE).map(<[String]>::to_vec));
        let shared = words(note.shared.as_deref().unwrap_or(""));
        free.extend(shared.windows(QUOTE).map(<[String]>::to_vec));
    }
    private.retain(|w| !free.contains(w));
    !private.is_empty()
        && any_text(&serde_json::to_value(thing).unwrap_or_default(), &|text| {
            words(text).windows(QUOTE).any(|w| private.contains(w))
        })
}

fn any_text(value: &Value, is: &dyn Fn(&str) -> bool) -> bool {
    match value {
        Value::String(text) => is(text),
        Value::Array(all) => all.iter().any(|v| any_text(v, is)),
        Value::Object(map) => map.values().any(|v| any_text(v, is)),
        _ => false,
    }
}

/// If two texts are the same but for spaces and case.
pub(crate) fn same_words(one: &str, other: &str) -> bool {
    let plain = |t: &str| t.split_whitespace().collect::<Vec<_>>().join(" ").to_lowercase();
    plain(one) == plain(other)
}
