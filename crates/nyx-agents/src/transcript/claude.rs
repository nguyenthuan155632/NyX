//! The lines Claude Code writes to the transcript of a session.
//!
//! Most of them are its own bookkeeping. Conversation is in the lines of type
//! `user` and `assistant`: a prompt is a `user` line whose content is a text,
//! each `text` and `tool_use` of the agent is a line of its own, and the result
//! of a tool is a `user` line with a `tool_result`, beside which `toolUseResult`
//! has it in a form to read. What the person says while the agent works is told by
//! other lines first: see [`queue`](super::queue). What the terminal says beside all
//! that is in [`notice`](super::notice).

use serde_json::{Map, Value};

use super::picture::{Picture, PictureSource, inline};
use super::queue::{self, From, QueueNews};
use super::result::{counted, diff, excerpt, of_command, output};
use super::subagent::{self, SubAgent, millis};
use super::notice::{Notice, NoticeKind};
use super::{Outcome, Row, StepDetail, StepKind, limits, local, notice, pasted, refusal, step};
use crate::Millis;
use crate::info::{self, Info};
use crate::text::{capped, file_name, one_line};

/// What a `user` line starts with when Claude Code wrote it, not the person.
const NOT_TYPED: [&str; 9] = ["<command-name>", "<command-message>", "<local-command-", "<system-reminder>", "<task-notification>", "<agent-message", "<bash-", "[Request interrupted", "Caveat: "];

/// What `line` adds to the conversation. `side`: the transcript is of a subagent.
pub(super) fn rows(line: &str, side: bool) -> Vec<Row> {
    // Before it is parsed: most lines are neither, and some are long.
    if !line.contains("\"user\"") && !line.contains("\"assistant\"") && !line.contains("\"permission-mode\"") && !line.contains("\"queue-operation\"") && !line.contains("\"queued_command\"") && !notice::may_be(line) {
        return Vec::new();
    }
    let Ok(Value::Object(top)) = serde_json::from_str::<Value>(line) else {
        return Vec::new();
    };
    let flag = |key: &str| top.get(key).and_then(Value::as_bool).unwrap_or(false);
    if flag("isSidechain") && !side {
        return Vec::new();
    }
    let id = top.get("uuid").and_then(Value::as_str).unwrap_or_default();
    let content = top.get("message").and_then(|message| message.get("content"));
    // What the agent is told of a conversation that was summed up is not the person's.
    if flag("isCompactSummary") {
        return match content {
            Some(Value::String(text)) => notice::of_summary(id, text),
            Some(Value::Array(blocks)) => notice::of_summary(id, &text_in(blocks)),
            _ => Vec::new(),
        };
    }
    if flag("isMeta") {
        let Some(text) = content.and_then(Value::as_str) else { return Vec::new() };
        return match subagent::told_more(&top, text).filter(|_| side) {
            Some(said) => prompt(id, said, Vec::new(), From::Unsaid, None).into_iter().collect(),
            None => {
                let fired = said_by_schedule(&top, text).map(|text| Row::Queue(QueueNews::Fired { text }));
                fired.into_iter().chain(notice::of_user(id, &top, text)).collect()
            }
        };
    }
    let mut rows: Vec<Row> = Some(runs(&top)).filter(|info| !info.is_empty()).map(Row::Runs).into_iter().collect();
    rows.append(&mut match (top.get("type").and_then(Value::as_str), content) {
        (Some("user"), Some(Value::String(text))) => match local::printed(text) {
            Some(markdown) => vec![Row::Message { id: id.to_string(), markdown }],
            None => match notice::of_user(id, &top, text) {
                none if none.is_empty() && of_the_person(&top, side) => prompt(id, text, Vec::new(), from(&top), at(&top)).into_iter().collect(),
                told => told,
            },
        },
        (Some("user"), Some(Value::Array(blocks))) => of_user(id, blocks, &top, line),
        (Some("assistant"), Some(Value::Array(blocks))) => of_assistant(id, blocks, &top),
        (Some("system"), None) => match local::of_system(id, &top) {
            none if none.is_empty() => notice::of_system(id, &top),
            told => told,
        },
        (Some("queue-operation"), None) => queue::operation(&top, at(&top), said_by_person).into_iter().collect(),
        (Some("attachment"), None) => match queue::taken_up(&top, side) {
            Some(Value::String(text)) => prompt(id, text, Vec::new(), From::Queue(None), at(&top)).into_iter().collect(),
            Some(Value::Array(blocks)) => prompt(id, &text_in(blocks), pictures(id, blocks, PictureSource::Prompt, line), From::Queue(None), at(&top)).into_iter().collect(),
            _ => notice::of_attachment(id, &top),
        },
        _ => Vec::new(),
    });
    rows.extend(subagent::notice(&top).map(Row::Subagent));
    rows
}

/// When a line was written.
fn at(top: &Map<String, Value>) -> Option<Millis> {
    top.get("timestamp").and_then(Value::as_str).and_then(millis)
}

/// So many milliseconds as whole seconds. Less than one is not worth telling.
pub(super) fn seconds(millis: Option<u64>) -> Option<u32> {
    millis.and_then(|millis| u32::try_from(millis / 1000).ok()).filter(|seconds| *seconds > 0)
}

/// What the agent runs with, as each of its answers and each prompt says it.
fn runs(top: &Map<String, Value>) -> Info {
    let text = |key: &str| top.get(key).and_then(Value::as_str);
    let model = top.get("message").and_then(|message| text_of(message, "model"));
    Info { model: model.and_then(info::model), model_id: model.and_then(info::model_id), effort: text("effort").and_then(info::word), mode: text("permissionMode").and_then(info::mode), ..Info::default() }
}

/// Whether a `user` line is of the person. A plugin or a schedule writes such lines too,
/// and to a subagent others speak.
fn of_the_person(top: &Map<String, Value>, side: bool) -> bool {
    let origin = top.get("origin");
    let from = origin.and_then(|origin| origin.get("kind")).and_then(Value::as_str);
    side || from.is_none_or(|from| from == "human") || queue::through_plugin(origin)
}

/// Whether the prompt in a `user` line waited before it.
fn from(top: &Map<String, Value>) -> From {
    match top.get("promptSource").and_then(Value::as_str) {
        Some("typed") => From::Typed,
        Some("queued") => From::Queue(top.get("sentAtMs").and_then(Value::as_u64)),
        _ => From::Unsaid,
    }
}

/// `text` as it waited, when a schedule gave it to the agent. That it did is told by
/// another line.
fn said_by_schedule(top: &Map<String, Value>, text: &str) -> Option<String> {
    let is = top.get("promptSource").and_then(Value::as_str) == Some("system") && top.get("origin").is_none_or(Value::is_null);
    said_by_person(text).filter(|_| is)
}

/// `text` as the person typed it, unless Claude Code wrote it.
fn said_by_person(text: &str) -> Option<String> {
    let command = local::typed(text);
    let text = command.as_deref().unwrap_or(text).trim();
    (!NOT_TYPED.iter().any(|start| text.starts_with(start))).then(|| pasted::unmarked(text))
}

fn prompt(id: &str, text: &str, pictures: Vec<Picture>, from: From, at: Option<Millis>) -> Option<Row> {
    let text = said_by_person(text).filter(|text| !(text.is_empty() && pictures.is_empty()))?;
    Some(Row::Prompt { id: id.to_string(), text, pictures, from, at })
}

/// The words among `blocks`.
fn text_in(blocks: &[Value]) -> String {
    blocks.iter().filter(|block| kind_of(block) == Some("text")).filter_map(|block| text_of(block, "text")).collect::<Vec<_>>().join("\n")
}

fn kind_of(block: &Value) -> Option<&str> {
    block.get("type").and_then(Value::as_str)
}

fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str).filter(|text| !text.is_empty())
}

/// The pictures among `blocks` of `line`, for the item or the call `id`.
fn pictures(id: &str, blocks: &[Value], source: PictureSource, line: &str) -> Vec<Picture> {
    let sources = blocks.iter().filter(|block| kind_of(block) == Some("image")).filter_map(|block| block.get("source"));
    let known = sources.filter_map(|source| Some((text_of(source, "data")?, text_of(source, "media_type"))));
    known.enumerate().filter_map(|(i, (data, media_type))| inline(format!("{id}:{i}"), source, media_type, data, line)).collect()
}

/// The pictures that the call `id` gave back. A file that was read is beside
/// the result too, and is taken from there when it is nowhere else.
fn given(id: &str, block: &Value, beside: Option<&Value>, line: &str) -> Vec<Picture> {
    let found = pictures(id, block.get("content").and_then(Value::as_array).map_or(&[], Vec::as_slice), PictureSource::Tool, line);
    if !found.is_empty() {
        return found;
    }
    let file = beside.filter(|beside| kind_of(beside) == Some("image")).and_then(|beside| beside.get("file"));
    let read = file.and_then(|file| inline(format!("{id}:0"), PictureSource::Tool, text_of(file, "type"), text_of(file, "base64")?, line));
    read.into_iter().collect()
}

fn of_user(id: &str, blocks: &[Value], top: &Map<String, Value>, line: &str) -> Vec<Row> {
    let results: Vec<&Value> = blocks.iter().filter(|block| kind_of(block) == Some("tool_result")).collect();
    if results.is_empty() {
        if let Some(stopped) = notice::interrupted(id, &text_in(blocks)) {
            return vec![stopped];
        }
        // A prompt with a picture.
        return prompt(id, &text_in(blocks), pictures(id, blocks, PictureSource::Prompt, line), from(top), at(top)).into_iter().collect();
    }
    // What is beside the results is of the only one, when there is one.
    let beside = top.get("toolUseResult").filter(|_| results.len() == 1);
    let row = |block: &&Value| {
        let id = text_of(block, "tool_use_id")?;
        let said = said(block);
        let mut outcome = Outcome { pictures: given(id, block, beside, line), at: at(top), ..outcome(block, beside) };
        outcome.refused = outcome.failed && refusal::is_refused(top, &said);
        if outcome.refused && refusal::is_a_no(&said) {
            (outcome.excerpt, outcome.detail) = (None, false);
        }
        let row = Row::Outcome { id: id.to_string(), outcome };
        // What the person said instead is a prompt like any other.
        let words = refusal::instead(&said).and_then(|words| prompt(&format!("{id}:said"), words, Vec::new(), From::Unsaid, None));
        Some(std::iter::once(row).chain(words))
    };
    let again = subagent::resumed(beside, at(top)).map(Row::Subagent);
    results.iter().filter_map(row).flatten().chain(again).collect()
}

fn of_assistant(id: &str, blocks: &[Value], top: &Map<String, Value>) -> Vec<Row> {
    let thinks = |block: &Value| matches!(kind_of(block), Some("thinking" | "redacted_thinking"));
    let id = |i: usize| if i == 0 { id.to_string() } else { format!("{id}#{i}") };
    let row = |(i, block): (usize, &Value)| match kind_of(block)? {
        "text" => {
            let markdown = text_of(block, "text")?.trim();
            if top.get("isApiErrorMessage").and_then(Value::as_bool) == Some(true) {
                return Notice::saying(&id(i), NoticeKind::Error, markdown).map(Row::Notice);
            }
            // It stands where the agent was not asked for an answer, and the terminal does not show it.
            let unasked = markdown == "No response requested." && top.get("message").and_then(|message| text_of(message, "model")) == Some("<synthetic>");
            (!markdown.is_empty() && !unasked).then(|| Row::Message { id: id(i), markdown: markdown.to_string() })
        }
        "tool_use" => call(text_of(block, "id")?, text_of(block, "name").unwrap_or_default(), block.get("input").unwrap_or(&Value::Null), at(top)),
        _ if thinks(block) => {
            let text = text_of(block, "thinking").map(str::trim).filter(|text| !text.is_empty());
            // The time is that of the line, so it is known only of a thought that is alone there.
            let millis = top.get("thinkingDurationMs").and_then(Value::as_u64).filter(|_| blocks.iter().filter(|block| thinks(block)).count() == 1);
            Some(Row::Thought { id: id(i), text: text.map(String::from), seconds: seconds(millis) })
        }
        _ => None,
    };
    blocks.iter().enumerate().filter_map(row).collect()
}

/// The step that a call of `tool` with `input` starts, at `at`.
fn call(id: &str, tool: &str, input: &Value, at: Option<Millis>) -> Option<Row> {
    let field = |key: &str| text_of(input, key);
    let file = field("file_path").or(field("notebook_path"));
    let named = |verb: &str| format!("{verb} {}", file.map_or("a file", file_name));
    let (kind, title) = match tool {
        "Bash" | "PowerShell" => (StepKind::Run, format!("Run {}", one_line(field("command").unwrap_or_default().lines().next().unwrap_or_default(), 60))),
        "Read" => (StepKind::Read, named("Read")),
        "Edit" | "MultiEdit" | "NotebookEdit" => (StepKind::Edit, named("Edit")),
        "Write" => (StepKind::Edit, named("Write")),
        "Grep" | "Glob" | "WebSearch" | "ToolSearch" => (StepKind::Search, format!("Search for {}", field("pattern").or(field("query")).unwrap_or("something"))),
        "AskUserQuestion" => {
            let question = input.get("questions").and_then(|q| q.get(0)).and_then(|q| text_of(q, "question"));
            (StepKind::Other, format!("Ask: {}", question.unwrap_or("a question")))
        }
        "Agent" | "Task" => (StepKind::Agent, format!("Agent: {}", field("description").unwrap_or("a task"))),
        "" => (StepKind::Other, "Use a tool".to_string()),
        _ => (StepKind::Other, format!("Use {tool}")),
    };
    let mut step = step(id, kind, title);
    if kind == StepKind::Agent {
        let name = field("description").or(field("name")).unwrap_or("a task");
        step.agent = Some(Box::new(SubAgent::new(name, field("subagent_type"), field("model"), at)));
    }
    step.note = field("description").filter(|_| kind != StepKind::Agent).map(|note| capped(note, limits::NOTE));
    Some(Row::Call { step, file: file.filter(|_| kind == StepKind::Read).map(String::from), screen: shows_screen(tool, field("action")) })
}

/// Whether what `tool` gives back is a picture of a screen or a page. Those
/// that do several things are told what by an `action`.
fn shows_screen(tool: &str, action: Option<&str>) -> bool {
    tool.to_ascii_lowercase().contains("screenshot") || action.is_some_and(|action| matches!(action, "screenshot" | "zoom"))
}

/// The text of a `tool_result`, without its pictures.
fn said(block: &Value) -> String {
    match block.get("content") {
        Some(Value::String(text)) => text.clone(),
        Some(Value::Array(parts)) => parts.iter().filter(|part| kind_of(part) == Some("text")).filter_map(|part| text_of(part, "text")).collect::<Vec<_>>().join("\n"),
        _ => String::new(),
    }
}

/// What a command printed: what it wrote to both of its outputs.
fn printed(beside: &Value) -> Option<String> {
    let out = beside.get("stdout")?.as_str()?;
    let err = text_of(beside, "stderr");
    Some(match err {
        Some(err) if out.is_empty() => err.to_string(),
        Some(err) => format!("{}\n{err}", out.trim_end_matches('\n')),
        None => out.to_string(),
    })
}

/// The lines of a patch as Claude Code keeps it: parts, each with where it is
/// and its lines.
fn patch(beside: &Value) -> Option<Vec<String>> {
    let hunks = beside.get("structuredPatch")?.as_array()?;
    let mut lines = Vec::new();
    for hunk in hunks {
        let n = |key: &str| hunk.get(key).and_then(Value::as_u64).unwrap_or(0);
        lines.push(format!("@@ -{},{} +{},{} @@", n("oldStart"), n("oldLines"), n("newStart"), n("newLines")));
        lines.extend(hunk.get("lines").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).map(String::from));
    }
    Some(lines)
}

/// The lines of a file that was written new, as a diff that adds them all.
fn created(beside: &Value) -> Option<impl Iterator<Item = String> + '_> {
    let new = text_of(beside, "type") == Some("create");
    beside.get("content").and_then(Value::as_str).filter(|_| new).map(|content| content.lines().map(|line| format!("+{line}")))
}

/// What a subagent said in the end, from the result of its call.
fn reported(beside: &Value) -> String {
    let parts = beside.get("content").and_then(Value::as_array).into_iter().flatten();
    parts.filter(|part| kind_of(part) == Some("text")).filter_map(|part| text_of(part, "text")).collect::<Vec<_>>().join("\n").trim().to_string()
}

/// The status a failed command says it ended with.
fn exit_of(said: &str) -> Option<i64> {
    said.strip_prefix("Exit code ")?.split_whitespace().next()?.parse().ok()
}

fn outcome(block: &Value, beside: Option<&Value>) -> Outcome {
    let failed = block.get("is_error").and_then(Value::as_bool).unwrap_or(false);
    let said = said(block);
    let mut outcome = Outcome { failed, ..Outcome::default() };
    let beside = beside.filter(|beside| beside.is_object());
    if let Some(agent) = beside.and_then(subagent::of_result) {
        // One that was only started says nothing yet, and what the agent is told
        // of that is not for the person.
        outcome.detail = !agent.running && !beside.map(reported).unwrap_or_default().is_empty();
        outcome.agent = Some(agent);
    } else if let Some(text) = beside.and_then(printed) {
        let stopped = beside.and_then(|b| b.get("interrupted")).and_then(Value::as_bool).unwrap_or(false);
        outcome.result = if stopped { Some("interrupted".into()) } else { of_command(&text, exit_of(&said).filter(|_| failed)) };
        outcome.excerpt = excerpt(&text);
        outcome.detail = !text.trim().is_empty();
    } else if let Some(lines) = beside.and_then(patch) {
        if let Some(new) = beside.and_then(created) {
            (outcome.added, outcome.removed) = (Some(new.count() as u32), Some(0));
            outcome.title = beside.and_then(|b| text_of(b, "filePath")).map(|file| format!("Created {}", file_name(file)));
            outcome.detail = outcome.added != Some(0);
        } else {
            let (added, removed) = counted(lines.iter().filter(|line| !line.starts_with("@@")).map(String::as_str), false);
            (outcome.added, outcome.removed, outcome.detail) = (Some(added), Some(removed), !lines.is_empty());
        }
    } else if let Some(answers) = beside.and_then(|b| b.get("answers")).and_then(Value::as_object) {
        let all: Vec<&str> = answers.values().filter_map(Value::as_str).collect();
        outcome.result = Some(all.join("; ")).filter(|all| !all.is_empty());
    } else if failed {
        // Only what failed says how: a command without its output beside it.
        outcome.result = exit_of(&said).map(|code| format!("exit {code}"));
        outcome.excerpt = excerpt(&said);
        outcome.detail = !said.trim().is_empty();
    }
    outcome
}

/// The diff or the output in `line`, which has the result of call `id`.
pub(super) fn detail(line: &str, id: &str) -> Option<StepDetail> {
    let top: Value = serde_json::from_str(line).ok()?;
    if let Some(report) = top.as_object().and_then(subagent::report_in) {
        return Some(StepDetail::Output(output(report)));
    }
    let blocks = top.get("message")?.get("content")?.as_array()?;
    let results: Vec<&Value> = blocks.iter().filter(|block| kind_of(block) == Some("tool_result")).collect();
    let block = results.iter().find(|block| text_of(block, "tool_use_id") == Some(id))?;
    let beside = top.get("toolUseResult").filter(|beside| results.len() == 1 && beside.is_object());
    if beside.is_some_and(|beside| subagent::of_result(beside).is_some()) {
        return beside.map(reported).filter(|report| !report.is_empty()).map(|report| StepDetail::Output(output(&report)));
    }
    if let Some(text) = beside.and_then(printed) {
        return (!text.trim().is_empty()).then(|| StepDetail::Output(output(&text)));
    }
    if let Some(new) = beside.and_then(created) {
        let lines: Vec<String> = new.take(limits::DIFF_LINES + 1).collect();
        return Some(StepDetail::Diff(diff(lines.iter().map(String::as_str))));
    }
    if let Some(lines) = beside.and_then(patch) {
        return (!lines.is_empty()).then(|| StepDetail::Diff(diff(lines.iter().map(String::as_str))));
    }
    let said = said(block);
    (!said.trim().is_empty()).then(|| StepDetail::Output(output(&said)))
}
