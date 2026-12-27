use serde_json::json;

use super::*;
use crate::hook::{Agent, parse};

macro_rules! hook {
    ($agent:literal, $name:literal) => {
        include_str!(concat!("../../tests/fixtures/hooks/", $agent, "/", $name, ".json"))
    };
}

macro_rules! printed {
    ($name:literal) => {
        include_str!(concat!("../../tests/fixtures/answers/", $name, ".json")).trim_end()
    };
}

/// A state that waits for what the hook input `json` asks.
fn waiting(agent: Agent, json: &str) -> AgentState {
    let mut state = AgentState::new(agent, 0);
    state.apply(&parse(agent, json).unwrap(), 1);
    assert_eq!(state.status, Status::Waiting);
    state
}

fn ask(agent: Agent, json: &str) -> Ask {
    waiting(agent, json).ask.expect("an ask")
}

fn deny(message: &str) -> Decision {
    Decision::Deny { message: Some(message.into()) }
}

#[test]
fn claude_is_told_what_was_seen_to_work() {
    let bash = ask(Agent::Claude, hook!("claude", "permission_request_bash"));
    assert_eq!(claude_output(&bash, &Decision::Approve).as_deref(), Ok(printed!("approve")));
    assert_eq!(claude_output(&bash, &deny("Denied from the phone: use e.txt instead")).as_deref(), Ok(printed!("deny")));
    let question = ask(Agent::Claude, hook!("claude", "permission_request_question"));
    assert_eq!(claude_output(&question, &Decision::Choose { label: "Green".into() }).as_deref(), Ok(printed!("choose")));
    assert_eq!(claude_output(&question, &Decision::Reply { text: " Purple\n".into() }).as_deref(), Ok(printed!("reply")));
}

#[test]
fn a_denial_always_says_why() {
    let bash = ask(Agent::Claude, hook!("claude", "permission_request_bash"));
    for decision in [Decision::Deny { message: None }, deny("  ")] {
        let printed: serde_json::Value = serde_json::from_str(&claude_output(&bash, &decision).unwrap()).unwrap();
        assert_eq!(printed["hookSpecificOutput"]["decision"], json!({ "behavior": "deny", "message": DENIED }));
    }
    // Words instead of a yes are a no that says what to do, and whose words they are.
    let printed: serde_json::Value = serde_json::from_str(&claude_output(&bash, &Decision::Reply { text: " use pnpm\n".into() }).unwrap()).unwrap();
    assert_eq!(printed["hookSpecificOutput"]["decision"], json!({ "behavior": "deny", "message": format!("{INSTEAD}use pnpm") }));
    assert!(INSTEAD.ends_with("the user said:\n"));
}

#[test]
fn an_answer_has_to_fit_what_is_asked() {
    let bash = ask(Agent::Claude, hook!("claude", "permission_request_bash"));
    let question = ask(Agent::Claude, hook!("claude", "permission_request_question"));
    assert_eq!(claude_output(&bash, &Decision::Choose { label: "Green".into() }), Err(Refused::WrongKind));
    assert_eq!(claude_output(&bash, &Decision::Reply { text: " ".into() }), Err(Refused::Empty));
    assert_eq!(claude_output(&question, &Decision::Approve), Err(Refused::WrongKind));
    assert_eq!(claude_output(&question, &Decision::Choose { label: "Purple".into() }), Err(Refused::NoSuchOption));
    assert_eq!(claude_output(&question, &Decision::Reply { text: String::new() }), Err(Refused::Empty));
    // A question can be called off.
    assert!(claude_output(&question, &deny("later")).is_ok());
}

#[test]
fn several_questions_are_answered_in_the_terminal() {
    let input = json!({ "hook_event_name": "PermissionRequest", "session_id": "s", "tool_name": "AskUserQuestion", "tool_input": { "questions": [
        { "question": "Which color?", "options": [{ "label": "Red" }, { "label": "Blue" }] },
        { "question": "Which size?", "options": [{ "label": "S" }] },
    ] } });
    let two = ask(Agent::Claude, &input.to_string());
    assert!(two.needs_terminal && two.question == "Which color?");
    assert_eq!(claude_output(&two, &Decision::Choose { label: "Red".into() }), Err(Refused::NeedsTerminal));
    assert_eq!(claude_output(&two, &Decision::Reply { text: "Red".into() }), Err(Refused::NeedsTerminal));
    // Calling it off needs no answer to any of them.
    assert!(claude_output(&two, &Decision::Deny { message: None }).is_ok());
}

#[test]
fn a_plan_is_approved_with_what_the_tool_was_given() {
    let input = json!({ "hook_event_name": "PermissionRequest", "session_id": "s", "tool_name": "ExitPlanMode", "tool_input": { "plan": "1. Do it", "planFilePath": "/Users/sam/.claude/plans/do.md" } });
    let plan = ask(Agent::Claude, &input.to_string());
    let printed: serde_json::Value = serde_json::from_str(&claude_output(&plan, &Decision::Approve).unwrap()).unwrap();
    assert_eq!(printed["hookSpecificOutput"]["decision"], json!({ "behavior": "allow", "updatedInput": input["tool_input"] }));
}

#[test]
fn codex_gets_keys() {
    let asked = ask(Agent::Codex, hook!("codex", "permission_request"));
    assert_eq!(codex_keys(&asked, &Decision::Approve), Ok(Typed { keys: b"y", then: None }));
    assert_eq!(codex_keys(&asked, &Decision::Deny { message: None }), Ok(Typed { keys: b"\x1b", then: None }));
    assert_eq!(codex_keys(&asked, &deny(" use pnpm ")), Ok(Typed { keys: b"\x1b", then: Some("use pnpm".into()) }));
    assert_eq!(codex_keys(&asked, &Decision::Reply { text: "use pnpm".into() }), Ok(Typed { keys: b"\x1b", then: Some("use pnpm".into()) }));
    assert_eq!(codex_keys(&asked, &Decision::Reply { text: " ".into() }), Err(Refused::Empty));
    assert_eq!(codex_keys(&asked, &Decision::Choose { label: "1".into() }), Err(Refused::WrongKind));
}

#[test]
fn an_answer_is_for_the_ask_that_is_still_asked() {
    let mut state = waiting(Agent::Codex, hook!("codex", "permission_request"));
    let id = state.ask.as_ref().unwrap().id.clone();
    assert!(is_current(&state, &id) && may_type(&state, &id) && is_pending(&state, &id));
    assert!(!is_current(&state, "another") && !is_pending(&state, "another"));
    // The person answered at the Mac: Codex says that it works again.
    state.apply_osc7501("state=working:app=codex", 5_000);
    assert!(!is_current(&state, &id) && !may_type(&state, &id) && !is_pending(&state, &id));
}

#[test]
fn an_ask_behind_another_is_pending_and_not_current() {
    let mut state = AgentState::new(Agent::Claude, 0);
    for (i, command) in ["ls", "pwd"].into_iter().enumerate() {
        for event in ["PreToolUse", "PermissionRequest"] {
            let input = json!({ "hook_event_name": event, "session_id": "s", "tool_name": "Bash", "tool_use_id": format!("toolu_{i}"), "tool_input": { "command": command } });
            state.apply(&parse(Agent::Claude, &input.to_string()).unwrap(), 1);
        }
    }
    assert!(is_current(&state, "toolu_0") && !is_current(&state, "toolu_1") && is_pending(&state, "toolu_1"));
    state.withdraw("toolu_0", 2);
    assert!(is_current(&state, "toolu_1") && !is_pending(&state, "toolu_0"));
}
