//! What the decision of the person becomes: for Claude Code, what the hook
//! that waits prints, and for Codex, the keys that are typed into its prompt.
//!
//! Claude Code shows its question in the terminal while the hook runs, and
//! takes whichever answers first. Codex shows nothing until its hook is done,
//! so its hook says nothing and the answer is typed. Either way an answer is
//! good only for the ask it was given to, while that is still asked
//! ([`is_current`]).

use serde_json::{Value, json};

use crate::state::ask::PLAN;
use crate::state::{AgentState, Ask, AskKind, Status};

/// What the person decided.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Decision {
    /// The tool may run, this once.
    Approve,
    /// It may not, and the agent is told why if there is a message.
    Deny { message: Option<String> },
    /// One of the answers offered, by its label.
    Choose { label: String },
    /// An answer in the person's own words. To a permission it is a no, with
    /// the words as what to do instead.
    Reply { text: String },
}

/// Why a decision is not carried out. The ask stays in the terminal.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refused {
    /// The ask can only be answered in the terminal ([`Ask::needs_terminal`]).
    NeedsTerminal,
    /// A permission is allowed or denied, and a question gets an answer.
    WrongKind,
    /// The label is none of the answers offered.
    NoSuchOption,
    /// An answer with nothing in it.
    Empty,
}

impl std::fmt::Display for Refused {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Refused::NeedsTerminal => "this can only be answered in the terminal",
            Refused::WrongKind => "this is not an answer to what is asked",
            Refused::NoSuchOption => "this is none of the answers offered",
            Refused::Empty => "the answer is empty",
        })
    }
}

impl std::error::Error for Refused {}

/// What the agent is told when a denial says nothing.
pub const DENIED: &str = "The person denied this from their phone.";

/// What stands before the words of a person who says what to do instead. A bare
/// text would be taken for what the tool gave back, and not for an instruction:
/// these are the words that Claude Code itself writes for one typed at its prompt.
pub(crate) const INSTEAD: &str = "The user doesn't want to proceed with this tool use. The tool use was rejected (eg. if it was a file edit, the new_string was NOT written to the file). To tell you how to proceed, the user said:\n";

/// Whether the ask with this id is what `state` waits for right now: the one
/// that is shown, and that a typed answer would go to.
pub fn is_current(state: &AgentState, ask_id: &str) -> bool {
    state.status == Status::Waiting && state.ask.as_ref().is_some_and(|ask| ask.id == ask_id)
}

/// Whether the ask with this id is still asked, first or behind another: a
/// hook that waits for its answer goes on waiting.
pub fn is_pending(state: &AgentState, ask_id: &str) -> bool {
    state.status == Status::Waiting && state.asks().any(|ask| ask.id == ask_id)
}

/// What a `PermissionRequest` hook of Claude Code prints on standard output to
/// answer `ask` with `decision`: one line of JSON.
pub fn claude_output(ask: &Ask, decision: &Decision) -> Result<String, Refused> {
    let allowed = |input: Option<Value>| {
        let mut decision = json!({ "behavior": "allow" });
        if let Some(input) = input {
            decision["updatedInput"] = input;
        }
        decision
    };
    let denied = |message: Option<&str>| json!({ "behavior": "deny", "message": message.map(str::trim).filter(|m| !m.is_empty()).unwrap_or(DENIED) });
    let decided = match (&ask.kind, decision) {
        (_, Decision::Deny { message }) => denied(message.as_deref()),
        (_, _) if ask.needs_terminal => return Err(Refused::NeedsTerminal),
        // A plan is only taken as approved with what the tool was given.
        (AskKind::Permission { tool, .. }, Decision::Approve) => allowed((tool == PLAN).then(|| ask.input.clone())),
        (AskKind::Permission { .. }, Decision::Reply { text }) if text.trim().is_empty() => return Err(Refused::Empty),
        (AskKind::Permission { .. }, Decision::Reply { text }) => denied(Some(&format!("{INSTEAD}{}", text.trim()))),
        (AskKind::Choice { options }, Decision::Choose { label }) if options.iter().any(|option| option.label == *label) => allowed(Some(answered(ask, label))),
        (AskKind::Choice { .. }, Decision::Choose { .. }) => return Err(Refused::NoSuchOption),
        (AskKind::Choice { .. }, Decision::Reply { text }) if text.trim().is_empty() => return Err(Refused::Empty),
        (AskKind::Choice { .. }, Decision::Reply { text }) => allowed(Some(answered(ask, text.trim()))),
        (AskKind::Permission { .. }, Decision::Choose { .. }) | (AskKind::Choice { .. }, Decision::Approve) => return Err(Refused::WrongKind),
    };
    Ok(json!({ "hookSpecificOutput": { "hookEventName": "PermissionRequest", "decision": decided } }).to_string())
}

/// What the tool that asks was given, with the answer to its question.
fn answered(ask: &Ask, answer: &str) -> Value {
    let mut input = ask.input.clone();
    // The question as the tool wrote it, not as it was cut for showing.
    let question = input.get("questions").and_then(|q| q.get(0)).and_then(|q| q.get("question")).and_then(Value::as_str).unwrap_or(&ask.question).to_string();
    if let Value::Object(map) = &mut input {
        map.insert("answers".into(), json!({ question: answer }));
    }
    input
}

/// What is typed for Codex.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Typed {
    /// The keys for its question.
    pub keys: &'static [u8],
    /// What goes in its prompt after that, as a text that is sent.
    pub then: Option<String>,
}

/// The key of Codex for "Yes, proceed".
pub const CODEX_YES: &[u8] = b"y";
/// Escape: "No, and tell Codex what to do differently".
pub const CODEX_NO: &[u8] = b"\x1b";

/// What is typed into the terminal of Codex to answer `ask` with `decision`.
/// Type it only while [`may_type`] holds: once the question is gone, the same
/// keys are a text in its prompt.
pub fn codex_keys(ask: &Ask, decision: &Decision) -> Result<Typed, Refused> {
    if ask.needs_terminal {
        return Err(Refused::NeedsTerminal);
    }
    let said = |text: &Option<String>| text.as_deref().map(str::trim).filter(|text| !text.is_empty()).map(String::from);
    match (&ask.kind, decision) {
        (AskKind::Permission { .. }, Decision::Approve) => Ok(Typed { keys: CODEX_YES, then: None }),
        (AskKind::Permission { .. }, Decision::Deny { message }) => Ok(Typed { keys: CODEX_NO, then: said(message) }),
        (AskKind::Permission { .. }, Decision::Reply { text }) => said(&Some(text.clone())).map(|text| Typed { keys: CODEX_NO, then: Some(text) }).ok_or(Refused::Empty),
        _ => Err(Refused::WrongKind),
    }
}

/// Whether the keys for the ask with this id may be typed now: `state` waits,
/// and for this ask and no other.
pub fn may_type(state: &AgentState, ask_id: &str) -> bool {
    is_current(state, ask_id)
}

#[cfg(test)]
mod tests;
