//! A tool that the person, or a rule, did not let run: how that is told from
//! one that failed, what the person said instead, and what its step is called.

use serde_json::{Map, Value};

use super::StepKind;
use crate::answer::{DENIED, INSTEAD};

/// What Claude Code writes beside the result of a tool that it did not run. It
/// has `interrupted` too, for one that may have run.
const KINDS: [&str; 4] = ["user-rejected", "permission-rule", "automode-blocked", "cancelled"];
/// How it begins what the agent is told when the person said no.
const REJECTED: [&str; 2] = ["The user doesn't want to proceed with this tool use.", "The user doesn't want to take this action right now."];

/// Whether the tool whose result is `said`, in the line `top`, was refused.
pub(super) fn is_refused(top: &Map<String, Value>, said: &str) -> bool {
    match top.get("toolDenialKind").and_then(Value::as_str) {
        Some(kind) => KINDS.contains(&kind),
        None => is_a_no(said),
    }
}

/// Whether `said` is nothing but that the person said no: no reason to show.
pub(super) fn is_a_no(said: &str) -> bool {
    said == DENIED || REJECTED.iter().any(|start| said.starts_with(start))
}

/// What the person said is to be done instead, at the Mac or from a phone.
pub(super) fn instead(said: &str) -> Option<&str> {
    said.strip_prefix(INSTEAD).map(str::trim).filter(|words| !words.is_empty())
}

/// How a step that does something is called while it runs or waits for the
/// person, and once it is done.
const VERBS: [(&str, &str); 6] = [("Run", "Ran"), ("Edit", "Edited"), ("Write", "Wrote"), ("Search", "Searched"), ("Ask:", "Asked:"), ("Use", "Used")];

/// The title of a step that is done, or was refused, from its title before that.
/// One that says so already stays.
pub(super) fn settled(title: &str, refused: bool) -> String {
    let Some((verb, what)) = title.split_once(' ') else { return title.to_string() };
    let done = VERBS.iter().find(|(before, _)| *before == verb).map(|(_, done)| *done);
    match (refused, done) {
        (true, Some("Asked:")) => format!("Asked: {what}"),
        (true, _) if done.is_some() || matches!(verb, "Read" | "Agent:") => format!("Denied {}", what.strip_prefix("for ").filter(|_| verb == "Search").unwrap_or(what)),
        (_, Some(done)) => format!("{done} {what}"),
        _ => title.to_string(),
    }
}

/// How a refused step of `kind` came out.
pub(super) fn result(kind: StepKind) -> String {
    if kind == StepKind::Run { "not run".into() } else { "not done".into() }
}
