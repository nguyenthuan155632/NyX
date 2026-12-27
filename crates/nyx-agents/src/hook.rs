//! What a hook of an agent is given on standard input, read into one event for
//! both agents.
//!
//! Both name their events alike and send the same fields for them. A field that
//! is not known is ignored, an event that is not known is kept by its name
//! ([`Kind::Other`]), and a field of another type than expected counts as
//! absent: only an input that is no JSON object, or names no event, is refused.

use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use crate::info::Info;
use crate::text::one_line;
use crate::transcript::{SubMeta, subagent_meta, subagents_folder};

/// The agents whose hooks are read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Agent {
    Claude,
    Codex,
}

impl Agent {
    /// The name of its program, which is also how a hook command names it.
    pub fn program(self) -> &'static str {
        match self {
            Agent::Claude => "claude",
            Agent::Codex => "codex",
        }
    }

    pub fn from_program(name: &str) -> Option<Agent> {
        [Agent::Claude, Agent::Codex].into_iter().find(|agent| agent.program() == name)
    }
}

/// One event of a hook.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct HookEvent {
    pub agent: Agent,
    /// Empty when the hook named none.
    pub session_id: String,
    pub transcript_path: Option<PathBuf>,
    pub cwd: Option<PathBuf>,
    pub kind: Kind,
    /// It is of a subagent, not of the conversation the person has.
    pub subagent: Option<Subagent>,
    /// What it runs with, as far as this event says it. Of a subagent it is its own.
    pub info: Info,
}

/// The subagent that an event is of.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Subagent {
    pub id: String,
    /// `None` for one that the agent runs for itself, of which the person knows
    /// nothing.
    pub agent_type: Option<String>,
    /// What it was started for, when [`slim`] could find that out.
    pub name: Option<String>,
    /// The call that started it, which is the id of its step: the same.
    pub item: Option<String>,
}

/// What happened.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// `source` is `startup`, `resume`, `clear`, `compact` or `fork`.
    SessionStart { source: String },
    PromptSubmitted { prompt: String },
    /// A tool is about to run, whether or not it needs permission.
    ToolStarting { tool: String, input: Value, tool_use_id: Option<String> },
    /// The person is about to be asked whether `tool` may run, or, for the
    /// tool that asks questions, what they answer.
    PermissionAsked { tool: String, input: Value, suggestions: Vec<Value> },
    ToolDone { tool: String, failed: bool, tool_use_id: Option<String> },
    /// `background` has the subagents that go on, where the agent says that.
    TurnEnded { last_message: Option<String>, background: Option<Vec<Subagent>> },
    /// The turn ended with an error of the service.
    TurnFailed,
    /// `reason` is `stop`, `permission_denied`, `rewind` or `other`, where the
    /// agent says.
    Interrupted { reason: Option<String> },
    SubagentStarted,
    SubagentStopped,
    SessionEnded { reason: Option<String> },
    /// `kind` is `permission_prompt`, `idle_prompt` and the like.
    Notification { kind: String, message: String },
    /// An event this version does not read, by its name.
    Other(String),
}

/// Why an input is no event.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ParseError {
    NotJson,
    NotAnObject,
    /// It has no `hook_event_name`.
    NoEvent,
}

impl std::fmt::Display for ParseError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            ParseError::NotJson => "the hook input is not JSON",
            ParseError::NotAnObject => "the hook input is not a JSON object",
            ParseError::NoEvent => "the hook input names no event",
        })
    }
}

impl std::error::Error for ParseError {}

/// The event in `json`, the input of a hook of `agent`.
pub fn parse(agent: Agent, json: &str) -> Result<HookEvent, ParseError> {
    let value: Value = serde_json::from_str(json).map_err(|_| ParseError::NotJson)?;
    of_value(agent, &value)
}

/// The same for an input that is parsed already.
pub fn of_value(agent: Agent, value: &Value) -> Result<HookEvent, ParseError> {
    let input = value.as_object().ok_or(ParseError::NotAnObject)?;
    let name = text(input, "hook_event_name").ok_or(ParseError::NoEvent)?;
    let path = |key| text(input, key).map(PathBuf::from);
    Ok(HookEvent {
        agent,
        session_id: text(input, "session_id").unwrap_or_default(),
        transcript_path: path("transcript_path"),
        cwd: path("cwd"),
        kind: kind(&name, input),
        subagent: subagent(input),
        info: Info::of_hook(input),
    })
}

fn subagent(input: &Map<String, Value>) -> Option<Subagent> {
    let told = input.get(TOLD).and_then(Value::as_object);
    let of = |key| told.and_then(|told| text(told, key));
    Some(Subagent { id: text(input, "agent_id")?, agent_type: text(input, "agent_type"), name: of("name"), item: of("item") })
}

/// The subagents that still work when a turn ends.
fn background(input: &Map<String, Value>) -> Option<Vec<Subagent>> {
    let tasks = input.get("background_tasks")?.as_array()?.iter().filter_map(Value::as_object);
    let runs = |task: &&Map<String, Value>| text(task, "type").as_deref() == Some("subagent") && text(task, "status").is_none_or(|status| matches!(&*status, "running" | "pending"));
    let of = |task: &Map<String, Value>| Some(Subagent { id: text(task, "id")?, agent_type: text(task, "agent_type"), name: text(task, "description").map(|name| one_line(&name, NAME)), item: None });
    Some(tasks.filter(runs).filter_map(of).collect())
}

fn kind(name: &str, input: &Map<String, Value>) -> Kind {
    let tool = || text(input, "tool_name").unwrap_or_default();
    let tool_input = || input.get("tool_input").cloned().unwrap_or(Value::Null);
    let tool_use_id = || text(input, "tool_use_id");
    match name {
        "SessionStart" => Kind::SessionStart { source: text(input, "source").unwrap_or_default() },
        "UserPromptSubmit" => Kind::PromptSubmitted { prompt: text(input, "prompt").unwrap_or_default() },
        "PreToolUse" => Kind::ToolStarting { tool: tool(), input: tool_input(), tool_use_id: tool_use_id() },
        "PermissionRequest" => {
            let suggestions = input.get("permission_suggestions").and_then(Value::as_array).cloned().unwrap_or_default();
            Kind::PermissionAsked { tool: tool(), input: tool_input(), suggestions }
        }
        "PostToolUse" | "PostToolUseFailure" => Kind::ToolDone { tool: tool(), failed: name == "PostToolUseFailure", tool_use_id: tool_use_id() },
        "Stop" => Kind::TurnEnded { last_message: text(input, "last_assistant_message"), background: background(input) },
        "StopFailure" => Kind::TurnFailed,
        "Interrupt" => Kind::Interrupted { reason: text(input, "reason") },
        "SubagentStart" => Kind::SubagentStarted,
        "SubagentStop" => Kind::SubagentStopped,
        "SessionEnd" => Kind::SessionEnded { reason: text(input, "reason") },
        "Notification" => Kind::Notification { kind: text(input, "notification_type").unwrap_or_default(), message: text(input, "message").unwrap_or_default() },
        other => Kind::Other(other.to_string()),
    }
}

/// Field `key` when it is a text with something in it.
fn text(input: &Map<String, Value>, key: &str) -> Option<String> {
    input.get(key).and_then(Value::as_str).filter(|text| !text.is_empty()).map(String::from)
}

/// What [`slim`] adds to the input: what a subagent was started for.
const TOLD: &str = "nyx_subagent";
/// Longest name of a subagent, in characters.
const NAME: usize = 80;

/// Most bytes of a text in the input of a tool that [`slim`] keeps.
pub const SLIM_TEXT: usize = 2 * 1024;

/// The input of a hook as it goes to NyX, short enough for its socket: without
/// what the tool gave back, and with the long texts of what the tool was given
/// cut ([`SLIM_TEXT`]), as the contents of a file that is written. A question to
/// the person and a plan are kept whole: the answer has to repeat them.
///
/// An event of a subagent names it by an id only. `read` gives the text of a small
/// file that says what it was started for ([`SubMeta`]), which goes along.
pub fn slim(json: &str, read: impl FnOnce(&Path) -> Option<String>) -> Result<String, ParseError> {
    let mut value: Value = serde_json::from_str(json).map_err(|_| ParseError::NotJson)?;
    let input = value.as_object_mut().ok_or(ParseError::NotAnObject)?;
    input.remove("tool_response");
    input.remove(TOLD);
    let id = text(input, "agent_id");
    let beside = id.zip(text(input, "transcript_path")).and_then(|(id, path)| subagent_meta(&subagents_folder(Path::new(&path)), &id));
    if let Some(meta) = beside.and_then(|path| read(&path)).and_then(|meta| SubMeta::parse(&meta)) {
        input.insert(TOLD.into(), json!({ "name": meta.name, "item": meta.item }));
    }
    let whole = matches!(text(input, "tool_name").as_deref(), Some("AskUserQuestion" | "ExitPlanMode"));
    if let (false, Some(given)) = (whole, input.get_mut("tool_input")) {
        cut(given);
    }
    Ok(value.to_string())
}

fn cut(value: &mut Value) {
    match value {
        Value::String(text) if text.len() > SLIM_TEXT => *text = crate::text::capped(text, SLIM_TEXT),
        Value::Array(items) => items.iter_mut().for_each(cut),
        Value::Object(map) => map.values_mut().for_each(cut),
        _ => {}
    }
}

#[cfg(test)]
mod tests;
