//! What is said of a session: the segment in NyX's status bar, and the footer
//! that Codex draws. Both only of what Codex sent: a value that is not there, or
//! of an unexpected type, leaves out only itself.

use std::path::Path;

use serde_json::{Value, json};

/// `GPT-6.2 Sol · low fast · ctx 2% · $0.04 · 5h 6% · 7d 21%`
pub fn segment(state: &Value) -> String {
    let parts = [model(state), effort(state), used(state).map(|used| format!("ctx {used}")), cost(state)];
    parts.into_iter().flatten().chain(limits(state).into_iter().map(|(_, limit)| limit)).collect::<Vec<_>>().join(" · ")
}

fn text(value: &Value) -> Option<String> {
    value.as_str().map(str::trim).filter(|text| !text.is_empty()).map(String::from)
}

fn percent(value: &Value) -> Option<String> {
    value.as_f64().filter(|used| *used >= 0.0).map(|used| format!("{}%", used.floor()))
}

fn model(state: &Value) -> Option<String> {
    let model = &state["thread"]["model"];
    text(&model["display_name"]).or_else(|| text(&model["id"]))
}

/// How much it reasons, and the service tier when it is a special one, as Codex
/// writes them after the model: `low fast`.
fn effort(state: &Value) -> Option<String> {
    let words = [text(&state["thread"]["model"]["reasoning_level"]), tier(state)];
    let words: Vec<String> = words.into_iter().flatten().collect();
    (!words.is_empty()).then(|| words.join(" "))
}

fn tier(state: &Value) -> Option<String> {
    let model = &state["thread"]["model"];
    let tier = text(&model["service_tier"]).filter(|tier| !["default", "standard", "auto"].contains(&tier.as_str()))?;
    Some(text(&model["service_tier_display_name"]).unwrap_or(tier).to_lowercase())
}

/// How much of the context is used, as NyX counts it for every agent. Codex says
/// nothing before the first turn. What it calls the use leaves out what every
/// session has from the start, some 12,000 tokens; its footer has that number.
fn used(state: &Value) -> Option<String> {
    let context = &state["thread"]["usage"]["context"];
    let size = context["context_window_size"].as_f64().filter(|size| *size > 0.0);
    let counted = size.zip(context["used_tokens"].as_f64()).map(|(size, used)| json!(used * 100.0 / size));
    percent(&counted.unwrap_or_default()).or_else(|| used_of_codex(state))
}

fn used_of_codex(state: &Value) -> Option<String> {
    percent(&state["thread"]["usage"]["context"]["used_percentage"])
}

/// Two decimals; what is less than half a cent as `<$0.01`.
fn cost(state: &Value) -> Option<String> {
    let cost = state["thread"]["usage"]["cost"]["total_cost_usd"].as_f64().filter(|cost| *cost >= 0.0)?;
    Some(if cost > 0.0 && cost < 0.005 { "<$0.01".into() } else { format!("${cost:.2}") })
}

/// The windows of the rate limit with their length in minutes: `5h 6%`, `7d 21%`.
fn limits(state: &Value) -> Vec<(u64, String)> {
    let all = state["account"]["rate_limits"].as_array().map(Vec::as_slice).unwrap_or_default();
    // Some models have a limit of their own beside that of Codex.
    let Some(limit) = all.iter().find(|limit| limit["limit_id"] == "codex").or(all.first()) else { return Vec::new() };
    ["primary_limit", "secondary_limit"]
        .iter()
        .filter_map(|which| {
            let used = percent(&limit[which]["used_percent"])?;
            let minutes = limit[which]["window_minutes"].as_u64().unwrap_or(0);
            let name = match minutes {
                0 => "limit".into(),
                m if m % 1440 == 0 => format!("{}d", m / 1440),
                m if m % 60 == 0 => format!("{}h", m / 60),
                m => format!("{m}m"),
            };
            Some((minutes, format!("{name} {used}")))
        })
        .collect()
}

/// The footer as Codex wants it, with those items of `/statusline` that it tells
/// a status line about.
pub fn tree(state: &Value, home: Option<&Path>) -> Value {
    let chosen: Vec<&str> = state["config"]["statusline_items"].as_array().into_iter().flatten().filter_map(Value::as_str).collect();
    let mut children = Vec::new();
    for name in chosen {
        let Some((color, text)) = item(name, state, home) else { continue };
        if !children.is_empty() {
            children.push(json!(" · "));
        }
        children.push(json!({"type": "text", "props": {"color": color}, "children": [text]}));
    }
    json!({"type": "text", "props": {"maxLines": 1}, "children": children})
}

fn item(name: &str, state: &Value, home: Option<&Path>) -> Option<(&'static str, String)> {
    let thread = &state["thread"];
    let limit = |minutes: u64| limits(state).into_iter().find(|(length, _)| *length == minutes).map(|(_, limit)| limit);
    let tokens = |count: &Value, what: &str| count.as_u64().map(|count| format!("{count} {what}"));
    let text = match name {
        "model" => ("status-model", model(state)?),
        "model-with-reasoning" => ("status-model", [model(state), effort(state)].into_iter().flatten().collect::<Vec<_>>().join(" ")),
        "reasoning" => ("status-model", text(&thread["model"]["reasoning_level"])?),
        "fast-mode" => ("status-mode", tier(state)?),
        "provider" => ("status-model", text(&thread["model"]["provider"])?),
        "current-dir" => ("status-path", short(Path::new(&text(&thread["workspace"]["cwd"])?), home)),
        "project-name" => ("status-path", Path::new(thread["workspace"]["cwd"].as_str()?).file_name()?.to_string_lossy().into_owned()),
        "thread-name" | "thread-title" => ("status-thread", text(&thread["name"])?),
        "thread-id" => ("status-thread", text(&thread["id"])?),
        "run-state" => ("status-state", text(&thread["agent"]["state"])?),
        "permissions" => ("status-mode", text(&thread["permissions"]["display_name"])?),
        "approval-mode" => ("status-mode", text(&thread["approval"]["policy"])?),
        "context-used" => ("status-usage", format!("{} context used", used_of_codex(state)?)),
        "context-remaining" => ("status-usage", format!("{}% context left", 100u32.saturating_sub(used_of_codex(state)?.trim_end_matches('%').parse().ok()?))),
        "context-window-size" => ("status-usage", tokens(&thread["usage"]["context"]["context_window_size"], "window")?),
        "used-tokens" => ("status-usage", tokens(&thread["usage"]["context"]["used_tokens"], "used")?),
        "total-input-tokens" => ("status-usage", tokens(&thread["usage"]["total"]["total_input_tokens"], "in")?),
        "total-output-tokens" => ("status-usage", tokens(&thread["usage"]["total"]["output_tokens"], "out")?),
        "estimated-thread-cost" => ("status-usage", cost(state)?),
        "five-hour-limit" => ("status-limit", limit(300)?),
        "weekly-limit" => ("status-limit", limit(10080)?),
        "codex-version" => ("status-metadata", format!("v{}", text(&state["app"]["cli_version"])?)),
        "profile" => ("status-metadata", text(&state["config"]["profile"])?),
        "workspace-headline" => ("status-metadata", text(&state["account"]["workspace"]["headline"])?),
        _ => return None,
    };
    Some(text).filter(|(_, text)| !text.is_empty())
}

/// `path` with the home directory as `~`.
fn short(path: &Path, home: Option<&Path>) -> String {
    match home.and_then(|home| path.strip_prefix(home).ok()) {
        Some(rest) if rest.as_os_str().is_empty() => "~".into(),
        Some(rest) => format!("~/{}", rest.display()),
        None => path.display().to_string(),
    }
}
