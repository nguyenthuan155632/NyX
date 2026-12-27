//! What an agent asks of the person: whether a tool may run, or which of a few
//! answers they give.

use std::path::{Path, PathBuf};

use serde_json::Value;

use super::risky;
use crate::hook::Subagent;
use crate::text::{capped, file_name, one_line};

/// Longest question, note and label, in bytes.
const TEXT: usize = 2 * 1024;
/// Longest command, in bytes.
const COMMAND: usize = 8 * 1024;
/// Most answers offered.
const OPTIONS: usize = 12;

/// One thing asked.
#[derive(Clone, Debug, PartialEq)]
pub struct Ask {
    /// The same for as long as it is asked, and of no other ask of the agent:
    /// the id of the tool call, or the session and a number.
    pub id: String,
    pub question: String,
    /// It cannot be answered from afar: it has several questions, or lets
    /// several answers be chosen. Only the first question is told.
    pub needs_terminal: bool,
    pub kind: AskKind,
    /// The subagent that asks, when it is not the agent itself.
    pub subagent: Option<Subagent>,
    /// What the tool was given, for the answer to repeat.
    pub(crate) input: Value,
}

#[derive(Clone, Debug, PartialEq)]
pub enum AskKind {
    /// May `tool` run?
    Permission {
        tool: String,
        /// The shell command, when it is one.
        command: Option<String>,
        /// Where the agent works.
        folder: Option<PathBuf>,
        /// The command is one that is hard to take back ([`risky`]).
        risky: bool,
        /// What the agent says of it.
        note: Option<String>,
    },
    /// Which of `options`? Another answer can be typed.
    Choice { options: Vec<Choice> },
}

/// An answer that is offered.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Choice {
    pub label: String,
    pub note: Option<String>,
}

/// The tool of Claude Code that asks the person questions.
pub(crate) const QUESTIONS: &str = "AskUserQuestion";
/// The one that asks whether its plan is good.
pub(crate) const PLAN: &str = "ExitPlanMode";

impl Ask {
    /// The tool that asks.
    pub fn tool(&self) -> &str {
        match &self.kind {
            AskKind::Permission { tool, .. } => tool,
            AskKind::Choice { .. } => QUESTIONS,
        }
    }

    /// What the tool was given.
    pub fn input(&self) -> &Value {
        &self.input
    }
}

/// What `tool` asks with `input`, in `folder`.
pub(super) fn of(id: String, tool: &str, input: &Value, folder: Option<&Path>) -> Ask {
    if tool == QUESTIONS
        && let Some(ask) = choice(&id, input)
    {
        return ask;
    }
    let field = |key: &str| input.get(key).and_then(Value::as_str).filter(|text| !text.is_empty());
    let command = field("command").filter(|_| is_shell(tool)).map(|command| capped(command, COMMAND));
    let question = match (tool, field("file_path").or(field("notebook_path")).map(file_name)) {
        (PLAN, _) => "Go ahead with this plan?".to_string(),
        _ if command.is_some() => "Run this command?".to_string(),
        ("Read" | "Write", Some(file)) => format!("{tool} {file}?"),
        (_, Some(file)) if edits(tool) => format!("Edit {file}?"),
        (_, Some(file)) if !tool.is_empty() => format!("Allow {tool} on {file}?"),
        ("apply_patch", _) => "Apply this change to the files?".to_string(),
        _ if tool.is_empty() => "Allow this?".to_string(),
        _ => format!("Allow {tool}?"),
    };
    let note = field("description").or(field("plan")).map(|note| capped(note, TEXT));
    let risky = command.as_deref().is_some_and(|command| risky(tool, command));
    Ask {
        id,
        question,
        // A question that could not be read, and what Codex asks in its own way.
        needs_terminal: tool == QUESTIONS || tool.starts_with("request_user_input"),
        kind: AskKind::Permission { tool: tool.into(), command, folder: folder.map(Path::to_path_buf), risky, note },
        subagent: None,
        input: input.clone(),
    }
}

fn choice(id: &str, input: &Value) -> Option<Ask> {
    let questions = input.get("questions")?.as_array()?;
    let first = questions.first()?;
    let question = first.get("question")?.as_str().filter(|text| !text.is_empty())?;
    let text = |option: &Value, key: &str| option.get(key).and_then(Value::as_str).filter(|text| !text.is_empty()).map(|text| capped(text, TEXT));
    let given = first.get("options").and_then(Value::as_array).map(Vec::as_slice).unwrap_or_default();
    let options: Vec<Choice> = given.iter().filter_map(|option| Some(Choice { label: text(option, "label")?, note: text(option, "description") })).take(OPTIONS).collect();
    let several = first.get("multiSelect").and_then(Value::as_bool).unwrap_or(false);
    Some(Ask {
        id: id.to_string(),
        question: capped(question, TEXT),
        needs_terminal: questions.len() > 1 || several || options.len() != given.len(),
        kind: AskKind::Choice { options },
        subagent: None,
        input: input.clone(),
    })
}

/// Whether what `tool` is given is a command of a shell.
pub(crate) fn is_shell(tool: &str) -> bool {
    matches!(tool, "Bash" | "PowerShell" | "shell" | "exec" | "exec_command" | "local_shell")
}

/// Whether `tool` changes a part of the file it is given.
fn edits(tool: &str) -> bool {
    matches!(tool, "Edit" | "MultiEdit" | "NotebookEdit")
}

/// What an agent does while `tool` runs, in a few words.
pub(super) fn activity(tool: &str, input: &Value) -> String {
    let field = |key: &str| input.get(key).and_then(Value::as_str).filter(|text| !text.is_empty());
    match (field("command").filter(|_| is_shell(tool)), field("file_path").or(field("notebook_path")).map(file_name)) {
        (Some(command), _) => format!("Running {}", one_line(command.lines().next().unwrap_or_default(), 60)),
        (None, Some(file)) if tool == "Read" => format!("Reading {file}"),
        (None, Some(file)) if tool == "Write" || edits(tool) => format!("Editing {file}"),
        (None, Some(file)) if !tool.is_empty() => format!("Using {} on {file}", one_line(tool, 40)),
        _ if tool == QUESTIONS => "Asking".to_string(),
        _ if tool.is_empty() => "Using a tool".to_string(),
        _ => format!("Using {}", one_line(tool, 40)),
    }
}
