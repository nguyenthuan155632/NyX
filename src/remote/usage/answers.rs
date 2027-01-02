//! What the vendors answer when they are asked how much of the limits is used. Only the
//! limits are taken from it: whose they are is in there too, and is left where it is.

use nyx_agents::limits::{Window, seconds};
use serde_json::Value;

const DAY: u64 = 24 * 60;

/// The limits in the answer of Anthropic. `None` when it is no such answer.
///
/// It says the two of all models twice: as `five_hour` and `seven_day`, and among `limits`,
/// which alone has those of one model. Before there was that they had names of their own.
pub fn claude(answer: &Value) -> Option<Vec<Window>> {
    if !["five_hour", "seven_day", "limits"].iter().any(|key| answer.get(key).is_some()) {
        return None;
    }
    let named = |key: &str, minutes, label| {
        let limit = &answer[key];
        Window::new(minutes, used(limit, "utilization")?, at(&limit["resets_at"]), label)
    };
    let limits = answer["limits"].as_array().map(Vec::as_slice).unwrap_or_default();
    let listed = |limit: &Value, minutes, label: Option<&str>| Window::new(minutes, used(limit, "percent")?, at(&limit["resets_at"]), label);
    // One that stands for nothing has neither.
    let general = |kind: &str, minutes| limits.iter().find(|limit| limit["kind"] == kind).and_then(|limit| listed(limit, minutes, None)).filter(|window| window.used_pct > 0 || window.resets_at.is_some());
    let all = [named("five_hour", 300, None).or_else(|| general("session", 300)), named("seven_day", 7 * DAY, None).or_else(|| general("weekly_all", 7 * DAY))];
    let mut windows: Vec<Window> = all.into_iter().flatten().collect();
    let scoped = limits.iter().filter(|limit| limit["kind"] == "weekly_scoped").filter_map(|limit| listed(limit, 7 * DAY, Some(limit["scope"]["model"]["display_name"].as_str()?)));
    let before = [("seven_day_opus", "Opus"), ("seven_day_sonnet", "Sonnet")].into_iter().filter_map(|(key, model)| named(key, 7 * DAY, Some(model)));
    for window in scoped.chain(before).filter(|window| window.label.is_some()) {
        if windows.iter().all(|known| known.label != window.label) {
            windows.push(window);
        }
    }
    Some(windows)
}

/// The same of OpenAI, and what it calls the subscription.
pub fn codex(answer: &Value) -> Option<(Option<String>, Vec<Window>)> {
    answer.get("rate_limit")?;
    let windows = |limit: &Value, label: Option<&str>| {
        ["primary_window", "secondary_window"].map(|which| {
            let window = &limit[which];
            Window::new(window["limit_window_seconds"].as_u64()?.div_ceil(60), window["used_percent"].as_f64()?, at(&window["reset_at"]), label)
        })
    };
    let others = answer["additional_rate_limits"].as_array().into_iter().flatten();
    let others = others.filter_map(|other| Some(windows(&other["rate_limit"], Some(other["limit_name"].as_str()?))));
    Some((plan(&answer["plan_type"]), windows(&answer["rate_limit"], None).into_iter().chain(others.flatten()).flatten().collect()))
}

/// What a vendor calls a subscription, when it can be that: a word.
pub fn plan(name: &Value) -> Option<String> {
    let fits = |name: &&str| !name.is_empty() && name.len() <= 40 && name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_' || b == b'-');
    name.as_str().filter(fits).map(String::from)
}

/// The exact one where there is one: the other is rounded up, and Claude Code rounds down.
fn used(limit: &Value, key: &str) -> Option<f64> {
    limit[format!("{key}_precise")].as_f64().or(limit[key].as_f64())
}

fn at(time: &Value) -> Option<u64> {
    time.as_str().and_then(nyx_git::github::parse_time).and_then(|at| u64::try_from(at).ok()).or_else(|| seconds(time))
}
