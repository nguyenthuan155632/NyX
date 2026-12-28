//! NyX's hooks in Codex's `config.toml`.
//!
//! The file is changed as text: NyX's hooks are one block at its end, between
//! two lines that mark it, written as `[[hooks.<Event>]]` tables the way Codex
//! documents them. Nothing outside the block is touched, so comments, order and
//! other hooks stay as they are. A file that writes its hooks in a way such
//! tables cannot be added to is refused.

use super::{Edit, command};
use crate::hook::Agent;

/// The events NyX hears of. Codex has no other that says more.
pub const CODEX_EVENTS: [&str; 8] = ["SessionStart", "UserPromptSubmit", "PreToolUse", "PermissionRequest", "PostToolUse", "Stop", "Interrupt", "SessionEnd"];
/// The lines around NyX's hooks.
pub const CODEX_BEGIN: &str = "# >>> nyx agent hooks >>>";
pub const CODEX_END: &str = "# <<< nyx agent hooks <<<";

/// A text as a basic string of TOML.
fn quoted(text: &str) -> String {
    format!("\"{}\"", text.replace('\\', "\\\\").replace('"', "\\\""))
}

/// The block, from its first line to its last, without a new line at its end.
fn block() -> String {
    let mut lines = vec![CODEX_BEGIN.to_string(), "# Tell NyX what Codex does in a pane. `nyx setup` removes them.".to_string()];
    for event in CODEX_EVENTS {
        lines.extend([format!("[[hooks.{event}]]"), format!("[[hooks.{event}.hooks]]"), "type = \"command\"".to_string(), format!("command = {}", quoted(&command(Agent::Codex, event)))]);
    }
    lines.push(CODEX_END.to_string());
    lines.join("\n")
}

/// Where the block is in `text`: the bytes of its lines, with the new line
/// after its last. `Err` when only one of its two marks is there, or they are
/// there more than once.
fn found(text: &str) -> Result<Option<(usize, usize)>, String> {
    let mut at = 0;
    let (mut begins, mut ends) = (Vec::new(), Vec::new());
    for line in text.split_inclusive('\n') {
        match line.trim() {
            CODEX_BEGIN => begins.push(at),
            CODEX_END => ends.push(at + line.len()),
            _ => {}
        }
        at += line.len();
    }
    match (begins.as_slice(), ends.as_slice()) {
        ([], []) => Ok(None),
        ([begin], [end]) if begin < end => Ok(Some((*begin, *end))),
        _ => Err("the lines that mark NyX's hooks are not a pair".into()),
    }
}

/// The tables in NyX's block that are not NyX's. Codex adds what it was told at
/// the end of the file, before the comment that closes the block: so what the
/// person trusts (`[hooks.state…]`) gets into it, and is not to go with it.
fn of_others(block: &str) -> String {
    let mut others = String::new();
    let mut keep = false;
    for line in block.split_inclusive('\n') {
        let word = line.trim();
        if word == CODEX_END {
            break;
        }
        if word.starts_with('[') {
            let event = word.strip_prefix("[[hooks.").and_then(|rest| rest.strip_suffix("]]")).map(|name| name.strip_suffix(".hooks").unwrap_or(name));
            keep = !event.is_some_and(|event| CODEX_EVENTS.contains(&event));
        }
        if keep {
            others.push_str(line);
        }
    }
    others
}

/// The reason `[[hooks.<Event>]]` tables cannot be added to `text`, which is
/// the file without NyX's block: `hooks`, or the hooks of an event, are written
/// as a value there.
fn in_the_way(text: &str) -> Option<String> {
    let mut table = String::new();
    for line in text.lines().map(str::trim) {
        if let Some(header) = line.strip_prefix('[') {
            table = header.trim_start_matches('[').split(']').next().unwrap_or_default().split_whitespace().collect();
            continue;
        }
        let Some((key, _)) = line.split_once('=').filter(|_| !line.starts_with('#')) else {
            continue;
        };
        let key: String = key.split_whitespace().collect::<String>().replace(['"', '\''], "");
        let path = if table.is_empty() { key } else { format!("{table}.{key}") };
        let mut parts = path.split('.');
        if parts.next() == Some("hooks") && parts.next().is_none_or(|event| CODEX_EVENTS.contains(&event)) && parts.next().is_none() {
            return Some(format!("`{path}` is written as a value, not as [[hooks.<Event>]] tables"));
        }
    }
    None
}

/// `config.toml` with NyX's hooks in it: one for each of [`CODEX_EVENTS`], in a
/// block at the end of the file. A block that says something else, as one of an
/// older version, is replaced where it is. `None` is a file that is not there.
///
/// Codex runs a hook only once the person has let it, with `/hooks`: until
/// then these do nothing.
pub fn codex_install(text: Option<&str>) -> Edit {
    let text = text.unwrap_or_default();
    let refused = |why: String| Edit::Refused(format!("skipped: {why}; add the hooks by hand"));
    let place = match found(text) {
        Ok(place) => place,
        Err(why) => return refused(why),
    };
    let (before, after) = place.map_or((text, ""), |(begin, end)| (&text[..begin], &text[end..]));
    if let Some(why) = in_the_way(before).or_else(|| in_the_way(after)) {
        return refused(why);
    }
    let block = block();
    let new = match place {
        // What is of others goes before it, where a later one leaves it alone.
        Some((begin, end)) => match of_others(&text[begin..end]) {
            others if others.is_empty() => format!("{before}{block}\n{after}"),
            others => format!("{before}{}\n\n{block}\n{after}", others.trim_end()),
        },
        None if text.trim().is_empty() => format!("{block}\n"),
        None => {
            let gap = if text.ends_with("\n\n") { "" } else if text.ends_with('\n') { "\n" } else { "\n\n" };
            format!("{text}{gap}{block}\n")
        }
    };
    match (new == text, place) {
        (true, _) => Edit::Unchanged,
        (false, Some(_)) => Edit::Changed(new, "replace the agent hooks".into()),
        (false, None) => Edit::Changed(new, "add the agent hooks".into()),
    }
}

/// `config.toml` without NyX's block, and without the empty line that was put
/// before it. Everything else stays, byte for byte, also what Codex wrote into
/// the block.
pub fn codex_remove(text: Option<&str>) -> Edit {
    let text = text.unwrap_or_default();
    match found(text) {
        Ok(None) => Edit::Unchanged,
        Ok(Some((begin, end))) => {
            let before = &text[..begin];
            let others = of_others(&text[begin..end]);
            let before = if others.is_empty() && before.ends_with("\n\n") { &before[..before.len() - 1] } else { before };
            Edit::Changed(format!("{before}{others}{}", &text[end..]), "remove the agent hooks".into())
        }
        Err(why) => Edit::Refused(format!("skipped: {why}; remove the hooks by hand")),
    }
}
