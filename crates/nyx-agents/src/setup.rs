//! The hooks that tell NyX what an agent does, as text to put into the agent's
//! own configuration: `~/.claude/settings.json` and `~/.codex/config.toml`.
//!
//! Nothing here reads or writes a file. Each function takes what the file says
//! now and gives what it should say, or says that nothing changes, or refuses
//! with the reason: a file it does not understand is left to the person.
//! Adding twice is adding once, and removing takes away only what was added;
//! other hooks keep their place and their words.
//!
//! Every hook runs the same command with the agent and the event for its
//! arguments ([`command`]). Outside NyX it does nothing and says nothing, so the
//! hooks can stay when the agent runs in another terminal.

use crate::hook::Agent;

mod claude;
mod codex;
mod council;

pub use claude::{CLAUDE_ASK_TIMEOUT, CLAUDE_EVENTS, CLAUDE_TIMEOUT, claude_install, claude_remove};
pub use codex::{CODEX_BEGIN, CODEX_END, CODEX_EVENTS, codex_install, codex_remove};
pub use council::{COUNCIL_RULE, WAKE_TIMEOUT, council_install, council_remove, wake_command};

/// What a file should say.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Edit {
    /// It says it already.
    Unchanged,
    /// The new text of the file, and what was done to it, for the person.
    Changed(String, String),
    /// The file is left as it is, for this reason.
    Refused(String),
}

/// The command of the hook of `agent` for `event`: NyX's own program, by the
/// path every shell in a pane is given, told the agent and the event; what the
/// agent writes to the hook is read by it. Where that program is not there,
/// as outside NyX, the hook ends well at once and prints nothing.
pub fn command(agent: Agent, event: &str) -> String {
    format!("sh -c '[ -x \"$NYX_BIN\" ] || exit 0; exec \"$NYX_BIN\" agent {} {event}'", agent.program())
}

/// `command` is a hook of NyX for `agent`, of this version or another.
pub fn is_ours(agent: Agent, command: &str) -> bool {
    command.contains(&format!("\"$NYX_BIN\" agent {} ", agent.program()))
}

#[cfg(test)]
mod tests;
