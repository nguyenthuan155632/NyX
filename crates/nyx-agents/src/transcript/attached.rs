//! What the terminal of Claude Code says of its lines of type `attachment`. Most of them
//! are for the agent alone, and some of those are long: only what the terminal draws is
//! told, in its words.

use serde_json::{Map, Value};

use super::limits::NOTICE_TITLE;
use super::notice::{Notice, NoticeKind, around};

/// Before what kind of attachment it is, as each of these lines has it.
const MARK: &str = "\"attachment\":{\"type\":\"";

const KINDS: [&str; 9] = ["file", "compact_file_reference", "directory", "invoked_skills", "task_status", "goal_status", "hook_system_message", "hook_non_blocking_error", "hook_permission_decision"];

/// Whether `line` can be one of those below. Looked at before it is parsed.
pub(super) fn may_be(line: &str) -> bool {
    let kind = line.split_once(MARK).and_then(|(_, rest)| rest.split_once('"')).map(|(kind, _)| kind);
    kind.is_some_and(|kind| KINDS.contains(&kind))
}

/// What is drawn of `attachment`, if anything.
pub(super) fn notice(id: &str, attachment: &Map<String, Value>) -> Option<Notice> {
    let text = |key: &str| attachment.get(key).and_then(Value::as_str).map(str::trim).filter(|text| !text.is_empty());
    let is = |key: &str| attachment.get(key).and_then(Value::as_bool) == Some(true);
    let info = |title: String| Notice::new(id, NoticeKind::Info, Some(&title), None);
    match text("type")? {
        // One that the person named with an `@`.
        "file" => info(format!("Read {}{}", text("displayPath").or(text("filename"))?, length(attachment).unwrap_or_default())),
        // One that was read before the conversation was compacted.
        "compact_file_reference" => info(format!("Referenced file {}", text("displayPath").or(text("filename"))?)),
        "directory" => info(format!("Listed directory {}/", text("displayPath").or(text("path"))?.trim_end_matches('/'))),
        // After the conversation was compacted.
        "invoked_skills" => {
            let skills = attachment.get("skills")?.as_array()?;
            let names: Vec<&str> = skills.iter().filter_map(|skill| skill.get("name")?.as_str()).take(NOTICE_TITLE).collect();
            (!names.is_empty()).then(|| info(format!("Skills restored ({})", names.join(", "))))?
        }
        "task_status" => {
            let how = match text("status")? {
                "completed" => "completed in background",
                "running" => "still running in background",
                how @ ("failed" | "stopped" | "pending") => how,
                _ => return None,
            };
            Notice::new(id, NoticeKind::Task, Some(&around("Task \"", text("description")?, &format!("\" {how}"))), None)
        }
        // That a goal was set is said by the command that sets it.
        "goal_status" if is("sentinel") => None,
        "goal_status" if is("met") => info("Goal achieved".into()),
        "goal_status" if is("failed") => Notice::new(id, NoticeKind::Info, Some("Goal couldn't be achieved"), text("reason")),
        "goal_status" => info("Goal not yet met… continuing".into()),
        "hook_system_message" => Notice::saying(id, NoticeKind::Info, &format!("{} says: {}", text("hookName")?, text("content")?)),
        "hook_non_blocking_error" => {
            let why: Vec<&str> = [text("ending"), text("stderr").and_then(|said| said.lines().next())].into_iter().flatten().collect();
            let title = format!("{} hook failed", text("hookName")?);
            (!why.is_empty()).then(|| Notice::new(id, NoticeKind::Info, Some(&title), Some(&why.join(". "))))?
        }
        "hook_permission_decision" => {
            let did = match text("decision")? {
                "allow" => "Allowed",
                "deny" => "Denied",
                _ => return None,
            };
            info(format!("{did} by {} hook", text("hookEvent")?))
        }
        _ => None,
    }
}

/// How much of a file was read, where that is counted.
fn length(attachment: &Map<String, Value>) -> Option<String> {
    let content = attachment.get("content")?;
    let (count, one) = match content.get("type")?.as_str()? {
        "text" => (content.get("file")?.get("numLines")?.as_u64()?, "line"),
        "notebook" => (content.get("file")?.get("cells")?.as_array()?.len() as u64, "cell"),
        _ => return None,
    };
    Some(format!(" ({count} {one}{})", if count == 1 { "" } else { "s" }))
}
