//! NyX's hooks in Claude Code's `settings.json`.

use serde_json::{Map, Value, json};

use super::{Edit, command, is_ours};
use crate::hook::Agent;

/// The events NyX hears of, in the order they are written.
pub const CLAUDE_EVENTS: [&str; 13] = ["SessionStart", "UserPromptSubmit", "PreToolUse", "PermissionRequest", "PostToolUse", "PostToolUseFailure", "Notification", "SubagentStart", "SubagentStop", "Stop", "StopFailure", "Interrupt", "SessionEnd"];
/// Seconds a hook may take that only tells.
pub const CLAUDE_TIMEOUT: u64 = 5;
/// Seconds the hook of a permission may take: it waits for the answer of a
/// person who may be away, while Claude Code asks in the terminal as well.
pub const CLAUDE_ASK_TIMEOUT: u64 = 3600;

fn wanted(event: &str) -> Value {
    let timeout = if event == "PermissionRequest" { CLAUDE_ASK_TIMEOUT } else { CLAUDE_TIMEOUT };
    json!({ "type": "command", "command": command(Agent::Claude, event), "timeout": timeout })
}

fn ours(hook: &Value) -> bool {
    hook.get("command").and_then(Value::as_str).is_some_and(|command| is_ours(Agent::Claude, command))
}

/// The hooks of one group, when it is shaped as Claude Code documents it.
fn hooks_of(group: &Value) -> &[Value] {
    group.get("hooks").and_then(Value::as_array).map_or(&[], Vec::as_slice)
}

/// The settings in `text`, and its hooks checked: `Err` with the reason not to
/// touch a file that is shaped another way.
pub(super) fn read(text: Option<&str>) -> Result<Map<String, Value>, String> {
    let text = text.unwrap_or_default();
    let root: Value = if text.trim().is_empty() { json!({}) } else { serde_json::from_str(text).map_err(|err| format!("the settings are not JSON ({err})"))? };
    let Value::Object(root) = root else {
        return Err("the settings are not a JSON object".into());
    };
    if let Some(hooks) = root.get("hooks") {
        let hooks = hooks.as_object().ok_or("`hooks` is not an object")?;
        if let Some((event, _)) = hooks.iter().find(|(_, groups)| !groups.is_array()) {
            return Err(format!("`hooks.{event}` is not an array"));
        }
    }
    Ok(root)
}

/// Every hook in the settings that is one of `ours`, with its event.
pub(super) fn present(root: &Map<String, Value>, ours: impl Fn(&Value) -> bool) -> Vec<(&str, &Value)> {
    let events = root.get("hooks").and_then(Value::as_object).into_iter().flatten();
    let groups = events.flat_map(|(event, groups)| groups.as_array().into_iter().flatten().map(move |group| (event.as_str(), group)));
    groups.flat_map(|(event, group)| hooks_of(group).iter().filter(|hook| ours(hook)).map(move |hook| (event, hook))).collect()
}

/// Takes the hooks out that are `ours`, with the groups, the events and the `hooks` that
/// only they were in. How many there were.
pub(super) fn strip(root: &mut Map<String, Value>, ours: impl Fn(&Value) -> bool) -> usize {
    let Some(Value::Object(hooks)) = root.get_mut("hooks") else {
        return 0;
    };
    let mut gone = 0;
    for groups in hooks.values_mut().filter_map(Value::as_array_mut) {
        for group in groups.iter_mut() {
            if let Some(Value::Array(list)) = group.get_mut("hooks") {
                let before = list.len();
                list.retain(|hook| !ours(hook));
                gone += before - list.len();
                if before > list.len() && list.is_empty() {
                    *group = Value::Null;
                }
            }
        }
        groups.retain(|group| !group.is_null());
    }
    if gone > 0 {
        hooks.retain(|_, groups| groups.as_array().is_none_or(|groups| !groups.is_empty()));
        if hooks.is_empty() {
            root.shift_remove("hooks");
        }
    }
    gone
}

pub(super) fn written(root: Map<String, Value>) -> String {
    serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default() + "\n"
}

/// `settings.json` with NyX's hooks in it: one for each of [`CLAUDE_EVENTS`],
/// each in a group of its own at the end of its event, for every tool. Hooks of
/// NyX that are written another way, as by an older version, are replaced.
/// `None` and an empty text are a file that is not there. The keys keep their
/// order; the file is written with two spaces, as Claude Code writes it.
pub fn claude_install(text: Option<&str>) -> Edit {
    let mut root = match read(text) {
        Ok(root) => root,
        Err(why) => return Edit::Refused(format!("skipped: {why}; add the hooks by hand")),
    };
    let now = present(&root, ours);
    let right = now.len() == CLAUDE_EVENTS.len() && CLAUDE_EVENTS.iter().all(|event| now.iter().any(|(at, hook)| at == event && **hook == wanted(event)));
    if right {
        return Edit::Unchanged;
    }
    let replaced = strip(&mut root, ours);
    let hooks = root.entry("hooks").or_insert_with(|| json!({}));
    for event in CLAUDE_EVENTS {
        if let Some(groups) = hooks.as_object_mut().map(|hooks| hooks.entry(event).or_insert_with(|| json!([]))).and_then(Value::as_array_mut) {
            groups.push(json!({ "hooks": [wanted(event)] }));
        }
    }
    let what = if replaced > 0 { "replace the agent hooks" } else { "add the agent hooks" };
    Edit::Changed(written(root), what.into())
}

/// `settings.json` without NyX's hooks. Everything else stays.
pub fn claude_remove(text: Option<&str>) -> Edit {
    let mut root = match read(text) {
        Ok(root) => root,
        Err(why) => return Edit::Refused(format!("skipped: {why}; remove the hooks by hand")),
    };
    match strip(&mut root, ours) {
        0 => Edit::Unchanged,
        _ => Edit::Changed(written(root), "remove the agent hooks".into()),
    }
}
