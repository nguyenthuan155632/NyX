//! How much of the limits of a subscription is used, as the status lines of the agents
//! say it: each limit is for a window of time, and begins anew when that is over.

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::hook::Agent;
use crate::text::one_line;

/// Longest name of what a limit is for, in characters.
const LABEL: usize = 60;
/// Most windows that are taken from one that tells them.
const MOST: usize = 16;
/// The longest window there can be: a year.
const LONGEST: u32 = 366 * 24 * 60;

/// One limit.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Window {
    /// How long it is.
    pub minutes: u32,
    /// Whole percents, as a status line shows them: 41.9 is 41.
    pub used_pct: u8,
    /// When it is over, in seconds since 1970. `None` when nobody said.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub resets_at: Option<u64>,
    /// What it is for, when that is not all: the name of a model.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub label: Option<String>,
}

impl Window {
    /// `None` when these cannot be those of one.
    pub fn new(minutes: u64, used: f64, resets_at: Option<u64>, label: Option<&str>) -> Option<Self> {
        let minutes = u32::try_from(minutes).ok().filter(|minutes| (1..=LONGEST).contains(minutes))?;
        let used_pct = (used >= 0.0).then(|| used.min(100.0).floor() as u8)?;
        let label = label.map(|label| one_line(label, LABEL)).filter(|label| !label.is_empty());
        Some(Self { minutes, used_pct, resets_at: resets_at.filter(|at| *at > 0), label })
    }
}

/// What the status line of `agent` was given says of its limits. Nothing where it says
/// nothing, as Claude Code does before its first answer.
pub fn of_status(agent: Agent, state: &Value) -> Vec<Window> {
    match agent {
        Agent::Claude => of_claude(&state["rate_limits"]),
        Agent::Codex => of_codex(&state["account"]["rate_limits"]),
    }
}

/// Claude Code tells these two. It has one for what a gateway lets somebody spend as well,
/// which has no length.
fn of_claude(limits: &Value) -> Vec<Window> {
    let window = |key: &str, minutes| {
        let limit = &limits[key];
        Window::new(minutes, limit["used_percentage"].as_f64()?, seconds(&limit["resets_at"]), None)
    };
    [window("five_hour", 300), window("seven_day", 10_080)].into_iter().flatten().collect()
}

/// A limit can come without any of its windows, and then says nothing.
fn of_codex(limits: &Value) -> Vec<Window> {
    let windows = |limit: &Value| {
        // Some models have one of their own beside that of Codex.
        let label = if limit["limit_id"] == "codex" { None } else { limit["limit_name"].as_str().or(limit["limit_id"].as_str()) };
        ["primary_limit", "secondary_limit"].map(|which| {
            let window = &limit[which];
            Window::new(window["window_minutes"].as_u64()?, window["used_percent"].as_f64()?, seconds(&window["resets_at"]), label)
        })
    };
    limits.as_array().into_iter().flatten().flat_map(windows).flatten().take(MOST).collect()
}

/// A time in seconds since 1970, written as a number.
pub fn seconds(at: &Value) -> Option<u64> {
    at.as_u64().or_else(|| at.as_f64().filter(|at| *at > 0.0).map(|at| at as u64))
}

/// What came as JSON, from somebody who may have written anything. What is none of it is
/// left out.
pub fn read(windows: &Value) -> Vec<Window> {
    let one = |window: &Value| {
        let said = Window::deserialize(window).ok()?;
        Window::new(said.minutes.into(), said.used_pct.into(), said.resets_at, said.label.as_deref())
    };
    windows.as_array().into_iter().flatten().take(MOST).filter_map(one).collect()
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn window(minutes: u32, used_pct: u8, resets_at: u64) -> Window {
        Window { minutes, used_pct, resets_at: Some(resets_at), label: None }
    }

    #[test]
    fn claude_code_tells_two_windows() {
        let state: Value = serde_json::from_str(include_str!("../../../scripts/fixtures/claude-statusline.json")).unwrap();
        assert_eq!(of_status(Agent::Claude, &state), [window(300, 23, 1_738_425_600), window(10_080, 41, 1_738_857_600)]);
        // It leaves out one that is over, and has none before its first answer.
        let week = json!({"rate_limits": {"seven_day": {"used_percentage": 41, "resets_at": 1_738_857_600}, "spend_limit": {"used_percentage": 9, "resets_at": 1}}});
        assert_eq!(of_status(Agent::Claude, &week), [window(10_080, 41, 1_738_857_600)]);
        for nothing in [json!({}), json!({"rate_limits": null}), json!({"rate_limits": {"five_hour": null, "seven_day": {"used_percentage": "41"}}})] {
            assert_eq!(of_status(Agent::Claude, &nothing), [], "{nothing}");
        }
    }

    #[test]
    fn codex_tells_them_with_their_length() {
        let mut state: Value = serde_json::from_str(include_str!("../../../scripts/fixtures/codex-statusline-state.json")).unwrap();
        let both = [window(300, 6, 1_767_240_000), window(10_080, 21, 1_767_800_000)];
        assert_eq!(of_status(Agent::Codex, &state), both);
        // One of a model of its own says so.
        let own = json!({"limit_id": "codex_luna", "limit_name": "Luna\n", "primary_limit": {"used_percent": 99.5, "window_minutes": 60, "resets_at": null}, "secondary_limit": null});
        state["account"]["rate_limits"].as_array_mut().unwrap().insert(0, own);
        let luna = Window { minutes: 60, used_pct: 99, resets_at: None, label: Some("Luna".into()) };
        assert_eq!(of_status(Agent::Codex, &state), [&[luna], &both[..]].concat());
    }

    #[test]
    fn a_limit_of_codex_without_windows_says_nothing() {
        let state = json!({"account": {"rate_limits": [{"limit_id": "codex", "limit_name": null, "primary_limit": null, "secondary_limit": null}]}});
        assert_eq!(of_status(Agent::Codex, &state), []);
        assert_eq!(of_status(Agent::Codex, &Value::Null), []);
    }

    #[test]
    fn what_was_written_is_read_again_and_nothing_else_is() {
        let windows = vec![window(300, 6, 9), Window { resets_at: None, label: Some("Opus".into()), ..window(10_080, 100, 1) }];
        assert_eq!(read(&json!(windows)), windows);
        let odd = json!([{"minutes": 0, "used_pct": 1}, {"minutes": 9_999_999, "used_pct": 1}, {"minutes": 300}, {"minutes": 300, "used_pct": -1}, 7, {"minutes": 300, "used_pct": 200, "label": "a\u{7}\nb"}]);
        assert_eq!(read(&odd), [Window { minutes: 300, used_pct: 100, resets_at: None, label: Some("a b".into()) }]);
        let many: Vec<Window> = (0..99).map(|n| window(300, 1, n + 1)).collect();
        assert_eq!((read(&json!(many)).len(), read(&json!({"a": 1})).len()), (MOST, 0));
    }

    #[test]
    fn a_percentage_is_a_whole_one() {
        let used = |used: f64| Window::new(300, used, None, None).map(|window| window.used_pct);
        assert_eq!([used(0.0), used(41.9), used(104.0), used(-1.0), used(f64::NAN)], [Some(0), Some(41), Some(100), None, None]);
    }
}
