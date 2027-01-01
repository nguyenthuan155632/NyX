//! The commands that can be typed after a `/` to an agent, and the skills that Codex has
//! after a `$`, for a phone that offers them.
//! Their words are of files that anybody can have written, so they are made to look
//! like what they are.

use serde::{Deserialize, Serialize};

use crate::clip;
use crate::file_name::is_hidden;
use crate::limits::{MAX_AGENT_BYTES, MAX_COMMAND_NAME, MAX_COMMAND_WORDS, MAX_COMMANDS};

/// What the reply to `agent_commands` has.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCommands {
    pub commands: Vec<AgentCommand>,
}

/// One command.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AgentCommand {
    /// With the `/` or the `$`: what is sent, whole.
    pub name: String,
    /// Other names of it, each with that sign.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    /// What it does, in a line. Left out when its file does not say.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub about: Option<String>,
    /// What can come after it, as `[instructions]`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub args: Option<String>,
    pub source: CommandSource,
    /// Without anything after it, it opens something in the terminal of the agent, which
    /// is answered with keys there.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub opens: Option<CommandOpens>,
}

/// Where a command is from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandSource {
    Builtin,
    /// The person has it for all projects.
    User,
    /// It came with the project.
    Project,
    Plugin,
    Skill,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CommandOpens {
    Menu,
}

impl AgentCommands {
    pub(crate) fn tidy(mut self) -> Self {
        self.commands.retain_mut(AgentCommand::tidy);
        clip::first(&mut self.commands, MAX_COMMANDS, MAX_AGENT_BYTES);
        self
    }
}

impl AgentCommand {
    /// Whether it can be sent. A name cannot be cut or cleaned: that would be another.
    fn tidy(&mut self) -> bool {
        self.aliases.retain(|name| is_name(name));
        self.about = self.about.take().and_then(|about| line(&about));
        self.args = self.args.take().and_then(|args| line(&args));
        is_name(&self.name)
    }
}

fn is_name(name: &str) -> bool {
    let named = name.strip_prefix(['/', '$']).is_some_and(|name| !name.is_empty());
    named && name.chars().count() <= MAX_COMMAND_NAME && !name.chars().any(|c| c.is_whitespace() || c.is_control() || is_hidden(c))
}

/// `text` on one line, with nothing in it that cannot be seen, and not too long.
fn line(text: &str) -> Option<String> {
    let clean: String = text.chars().map(|c| if c.is_whitespace() { ' ' } else { c }).filter(|c| !c.is_control() && !is_hidden(*c)).collect();
    let clean = clean.split(' ').filter(|word| !word.is_empty()).collect::<Vec<_>>().join(" ");
    if clean.chars().count() <= MAX_COMMAND_WORDS {
        return (!clean.is_empty()).then_some(clean);
    }
    let start: String = clean.chars().take(MAX_COMMAND_WORDS - 1).collect();
    Some(start.trim_end().to_owned() + "…")
}
