//! What can be typed after a `/` to the agent, and a skill after a `$`, as Codex has them.

use nyx_remote::{AgentCommand, AgentCommands, CommandOpens, CommandSource};

use CommandSource::{Builtin, Plugin, Project, Skill, User};

/// The name, what it does, what can come after it, where it is from, and whether it
/// opens a menu.
const ALL: [(&str, &str, &str, CommandSource, bool); 15] = [
    ("/changelog", "Write the entry for what is staged", "[version]", Project, false),
    ("/db:migrate", "Make a migration and try it on a copy", "<name>", Project, false),
    ("/standup", "Sum up what was done since yesterday", "", User, false),
    ("/release-check", "", "", Skill, false),
    ("$tidy-up", "Put the files of a folder in order", "", Skill, false),
    ("/tests:flaky", "Run a test until it fails", "<test> [times]", Plugin, false),
    ("/clear", "Start a new session with empty context", "[name]", Builtin, false),
    ("/compact", "Free up context by summarizing the conversation so far", "[instructions]", Builtin, false),
    ("/config", "Open the settings", "[key=value ...]", Builtin, true),
    ("/context", "Show what fills the context", "[all]", Builtin, false),
    ("/mcp", "Manage the MCP servers", "", Builtin, true),
    ("/model", "Switch the model", "[model]", Builtin, true),
    ("/permissions", "Manage which tools may run", "", Builtin, true),
    ("/resume", "Go on with an earlier session", "[session]", Builtin, true),
    ("/usage", "Show cost, plan limits and activity", "", Builtin, true),
];

pub fn all() -> AgentCommands {
    let some = |text: &str| Some(text.to_owned()).filter(|text| !text.is_empty());
    let aliases = |name: &str| match name {
        "/clear" => vec!["/reset".into(), "/new".into()],
        "/usage" => vec!["/cost".into(), "/stats".into()],
        _ => Vec::new(),
    };
    let one = |(name, about, args, source, menu): (&str, &str, &str, CommandSource, bool)| AgentCommand {
        name: name.into(),
        aliases: aliases(name),
        about: some(about),
        args: some(args),
        source,
        opens: menu.then_some(CommandOpens::Menu),
    };
    AgentCommands { commands: ALL.map(one).into() }
}
