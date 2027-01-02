//! The lines Codex writes to the rollout of a session.
//!
//! The conversation is in its `event_msg` lines of type `item_completed`: what
//! the person wrote, what the agent said, each command with its output and each
//! change of files with its diff. A step is written once it is done, so none is
//! ever pending here. Codex does not promise this format.

use serde_json::Value;

use super::claude::seconds;
use super::file_url::path_of;
use super::notice::{Notice, NoticeKind};
use super::picture::{Picture, PictureSource};
use super::queue::From;
use super::result::{counted, diff, excerpt, of_command, output};
use super::{Row, Step, StepDetail, StepKind, limits, refusal, step};
use crate::info::{self, Info, Rights};
use crate::text::{capped, file_name, one_line};

/// What `line` says, when it is of an item that was completed.
fn completed(line: &str) -> Option<Value> {
    if !line.contains("item_completed") {
        return None;
    }
    let mut top: Value = serde_json::from_str(line).ok()?;
    let payload = top.get_mut("payload").map(Value::take)?;
    (top_is(&payload, "item_completed") && payload.get("item").is_some_and(Value::is_object)).then_some(payload)
}

/// That item.
fn item(line: &str) -> Option<Value> {
    completed(line)?.get_mut("item").map(Value::take)
}

fn top_is(payload: &Value, kind: &str) -> bool {
    payload.get("type").and_then(Value::as_str) == Some(kind)
}

fn text_of<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str).filter(|text| !text.is_empty())
}

/// The texts of the parts of a message.
fn words(item: &Value) -> String {
    let parts = item.get("content").and_then(Value::as_array).into_iter().flatten();
    parts.filter_map(|part| text_of(part, "text")).collect::<Vec<_>>().join("\n").trim().to_string()
}

/// What `line` adds to the conversation.
pub(super) fn rows(line: &str) -> Vec<Row> {
    let Some(payload) = completed(line) else {
        return runs(line).map(Row::Runs).or_else(|| ended(line).map(Row::Notice)).into_iter().collect();
    };
    let item = &payload["item"];
    let Some(id) = text_of(item, "id") else {
        return Vec::new();
    };
    let row = match text_of(item, "type").unwrap_or_default() {
        "UserMessage" => Some(words(item)).filter(|text| !text.is_empty()).map(|text| Row::Prompt { id: id.into(), text, pictures: Vec::new(), from: From::Typed, at: None }),
        "AgentMessage" => Some(words(item)).filter(|text| !text.is_empty()).map(|markdown| Row::Message { id: id.into(), markdown }),
        "CommandExecution" => Some(command(id, item)),
        "FileChange" => Some(change(id, item)),
        "Extension" if text_of(item, "kind") == Some("web.search") => {
            let title = format!("Searched the web for {}", text_of(item, "query").unwrap_or("something"));
            Some(Row::Done { step: done(step(id, StepKind::Search, title)), file: None, detail: false })
        }
        "ImageView" => text_of(item, "path").map(path_of).map(|path| {
            let path = path.as_ref();
            let mut step = done(step(id, StepKind::Read, format!("Read {}", file_name(path))));
            // The rollout has only the name of the file.
            step.pictures = vec![Picture::file(format!("{id}:0"), PictureSource::Read, path)];
            Row::Done { step, file: Some(path.to_string()), detail: false }
        }),
        "Reasoning" => Some(Row::Thought { id: id.into(), text: summary(item), seconds: seconds(took(&payload)) }),
        "ContextCompaction" => Notice::compacted(id).map(Row::Notice),
        // Its own housekeeping.
        _ => None,
    };
    row.into_iter().collect()
}

/// What it says of what it thought.
fn summary(item: &Value) -> Option<String> {
    let parts = item.get("summary_text").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str);
    Some(parts.collect::<Vec<_>>().join("\n\n").trim().to_string()).filter(|text| !text.is_empty())
}

/// How long an item took, in milliseconds.
fn took(payload: &Value) -> Option<u64> {
    let at = |key: &str| payload.get(key).and_then(Value::as_u64);
    at("completed_at_ms")?.checked_sub(at("started_at_ms")?)
}

/// How a turn ended: that the person stopped it, why it could not go on, or how long it took.
fn ended(line: &str) -> Option<Notice> {
    if !line.contains("\"turn_aborted\"") && !line.contains("\"task_complete\"") {
        return None;
    }
    let top: Value = serde_json::from_str(line).ok()?;
    let payload = top.get("payload")?;
    let id = format!("{}:end", text_of(payload, "turn_id")?);
    match text_of(payload, "type")? {
        "turn_aborted" if text_of(payload, "reason") == Some("interrupted") => Notice::interrupted(&id),
        "task_complete" if payload.get("error").is_some_and(Value::is_object) => {
            let why = text_of(&payload["error"], "message").unwrap_or("The turn ended with an error");
            Notice::saying(&id, NoticeKind::Error, why)
        }
        "task_complete" => Notice::worked(&id, payload.get("duration_ms")?.as_u64()?),
        _ => None,
    }
}

/// What it runs with: each turn says its settings, and so does each change of them
/// between two turns. Each answer says how much of the context it took.
fn runs(line: &str) -> Option<Info> {
    if !["\"turn_context\"", "\"thread_settings_applied\""].iter().any(|kind| line.contains(kind)) && !line.contains("\"token_count\"") {
        return None;
    }
    let top: Value = serde_json::from_str(line).ok()?;
    let payload = top.get("payload")?;
    if top_is(&top, "turn_context") {
        // It was called `mode` once.
        let policy = payload.get("sandbox_policy");
        let sandbox = policy.and_then(|policy| text_of(policy, "type").or(text_of(policy, "mode")));
        return Some(settings(payload, "effort", sandbox));
    }
    if top_is(payload, "thread_settings_applied") {
        let all = payload.get("thread_settings")?;
        return Some(settings(all, "reasoning_effort", all.get("permission_profile").and_then(|profile| sandbox_of(profile, all))));
    }
    let count = payload.get("info").filter(|_| top_is(payload, "token_count"))?;
    let used = count.get("last_token_usage")?.get("total_tokens")?.as_u64()?;
    let used = used.saturating_mul(100).checked_div(count.get("model_context_window")?.as_u64()?)?;
    Some(Info { context_pct: Some(info::percent(used.min(100) as u32)), ..Info::default() })
}

/// All that `said` has of the settings. `effort`: under which name it has that.
fn settings(said: &Value, effort: &str, sandbox: Option<&str>) -> Info {
    let known = |words: &[&'static str], said: Option<&str>| words.iter().copied().find(|word| said == Some(word));
    let (model, approval, reviewer) = (text_of(said, "model"), text_of(said, "approval_policy"), text_of(said, "approvals_reviewer"));
    let rights = Rights {
        approval: known(&["on-request", "never"], approval),
        reviewer: known(&["user", "auto_review"], reviewer),
        sandbox: known(&["read-only", "workspace-write", "danger-full-access"], sandbox),
    };
    let mode = match (approval, reviewer, sandbox) {
        (Some("never"), _, Some("danger-full-access")) => "bypass permissions".into(),
        (Some("on-request"), Some("auto_review"), _) => [Some("auto-review"), sandbox].into_iter().flatten().collect::<Vec<_>>().join(", "),
        _ => [approval, sandbox].into_iter().flatten().collect::<Vec<_>>().join(", "),
    };
    Info {
        model: model.and_then(info::model),
        model_id: model.and_then(info::model_id),
        effort: text_of(said, effort).and_then(info::word),
        mode: info::word(&mode),
        rights: Some(rights),
        ..Info::default()
    }
}

/// The sandbox that a permission profile stands for, as a change of the settings has only
/// that. `None` for one with rules of its own.
fn sandbox_of(profile: &Value, settings: &Value) -> Option<&'static str> {
    if top_is(profile, "disabled") {
        return Some("danger-full-access");
    }
    let named = settings.get("active_permission_profile").and_then(|active| text_of(active, "id"));
    if named == Some(":workspace") {
        return Some("workspace-write");
    }
    // Everything can be read, and that is all.
    let files = profile.get("file_system").filter(|files| top_is(files, "restricted"))?;
    let [only] = files.get("entries")?.as_array()?.as_slice() else { return None };
    let root = only.pointer("/path/value/kind").and_then(Value::as_str) == Some("root");
    (root && text_of(only, "access") == Some("read")).then_some("read-only")
}

fn done(mut step: Step) -> Step {
    step.pending = false;
    step
}

/// The command as a person would type it: what the shell was given.
fn typed(item: &Value) -> String {
    let argv: Vec<&str> = item.get("command").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    match argv.as_slice() {
        [shell, flag, script] if flag.starts_with('-') && !shell.is_empty() => script.to_string(),
        _ => argv.join(" "),
    }
}

fn command(id: &str, item: &Value) -> Row {
    let text = text_of(item, "aggregated_output").unwrap_or_default();
    let exit = item.get("exit_code").and_then(Value::as_i64);
    // What Codex made of the command: only reading, or only searching.
    let parsed: Vec<&Value> = item.get("parsed_cmd").and_then(Value::as_array).into_iter().flatten().collect();
    let all = |kind: &str| !parsed.is_empty() && parsed.iter().all(|part| text_of(part, "type") == Some(kind));
    let read = parsed.first().and_then(|part| text_of(part, "path").or(text_of(part, "name"))).filter(|_| all("read") && parsed.len() == 1);
    let failed = exit.is_some_and(|code| code != 0) || matches!(text_of(item, "status"), Some("failed" | "declined"));
    if let Some(file) = read.filter(|_| !failed) {
        return Row::Done { step: done(step(id, StepKind::Read, format!("Read {}", file_name(file)))), file: Some(file.to_string()), detail: false };
    }
    let (kind, title) = match parsed.first().and_then(|part| text_of(part, "query")).filter(|_| all("search")) {
        Some(query) => (StepKind::Search, format!("Searched for {query}")),
        None => (StepKind::Run, format!("Ran {}", one_line(typed(item).lines().next().unwrap_or_default(), 60))),
    };
    let declined = text_of(item, "status") == Some("declined");
    let mut step = done(step(id, kind, if declined { format!("Denied {}", one_line(typed(item).lines().next().unwrap_or_default(), 60)) } else { title }));
    step.failed = failed;
    step.result = if declined { Some(refusal::result(kind)) } else { of_command(text, exit).map(|result| capped(&result, limits::NOTE)) };
    step.excerpt = excerpt(text);
    Row::Done { step, file: None, detail: !text.trim().is_empty() }
}

/// The files of a change with their diffs.
fn changes(item: &Value) -> Vec<(&str, &Value)> {
    item.get("changes").and_then(Value::as_object).into_iter().flatten().map(|(path, change)| (path.as_str(), change)).collect()
}

/// The lines of the diff of one file. A file that is new and has no diff is
/// its content, added.
fn lines_of(change: &Value) -> Vec<String> {
    match (text_of(change, "unified_diff"), text_of(change, "content")) {
        (Some(diff), _) => diff.lines().map(String::from).collect(),
        (None, Some(content)) => content.lines().map(|line| format!("+{line}")).collect(),
        _ => Vec::new(),
    }
}

fn change(id: &str, item: &Value) -> Row {
    let files = changes(item);
    let title = match files.as_slice() {
        [(path, change)] => {
            let verb = match text_of(change, "type") {
                Some("add") => "Created",
                Some("delete") => "Deleted",
                _ => "Edited",
            };
            format!("{verb} {}", file_name(path))
        }
        many => format!("Edited {} files", many.len()),
    };
    let mut step = done(step(id, StepKind::Edit, title));
    let (mut added, mut removed, mut any) = (0, 0, false);
    for (_, change) in &files {
        let lines = lines_of(change);
        let (a, r) = counted(lines.iter().map(String::as_str), true);
        (added, removed, any) = (added + a, removed + r, any || !lines.is_empty());
    }
    (step.added, step.removed) = (Some(added), Some(removed));
    step.note = (files.len() > 1).then(|| capped(&files.iter().map(|(path, _)| file_name(path)).collect::<Vec<_>>().join(", "), limits::NOTE));
    step.failed = matches!(text_of(item, "status"), Some("failed" | "declined"));
    if text_of(item, "status") == Some("declined") {
        let what = if let [(path, _)] = files.as_slice() { file_name(path).to_string() } else { format!("{} files", files.len()) };
        step.title = one_line(&format!("Denied {what}"), limits::TITLE);
        step.result = Some(refusal::result(StepKind::Edit));
    }
    Row::Done { step, file: None, detail: any }
}

/// The diff or the output in `line`, which has the item `id`.
pub(super) fn detail(line: &str, id: &str) -> Option<StepDetail> {
    let item = item(line).filter(|item| text_of(item, "id") == Some(id))?;
    match text_of(&item, "type")? {
        "CommandExecution" => text_of(&item, "aggregated_output").filter(|text| !text.trim().is_empty()).map(|text| StepDetail::Output(output(text))),
        "FileChange" => {
            let files = changes(&item);
            let mut lines = Vec::new();
            for (path, change) in &files {
                if files.len() > 1 {
                    lines.push(format!("# {path}"));
                }
                lines.extend(lines_of(change));
            }
            (!lines.is_empty()).then(|| StepDetail::Diff(diff(lines.iter().map(String::as_str))))
        }
        _ => None,
    }
}
