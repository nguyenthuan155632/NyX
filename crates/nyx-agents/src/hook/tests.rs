use std::path::Path;

use serde_json::json;

use super::*;

macro_rules! fixture {
    ($agent:literal, $name:literal) => {
        include_str!(concat!("../../tests/fixtures/hooks/", $agent, "/", $name, ".json"))
    };
}

fn claude(json: &str) -> HookEvent {
    parse(Agent::Claude, json).expect("a hook input")
}

fn codex(json: &str) -> HookEvent {
    parse(Agent::Codex, json).expect("a hook input")
}

#[test]
fn a_session_of_claude_starts_and_ends() {
    let start = claude(fixture!("claude", "session_start"));
    assert_eq!(start.kind, Kind::SessionStart { source: "startup".into() });
    assert_eq!(start.session_id, "85e208aa-1068-4fbc-8129-01d6d2d117d4");
    assert_eq!(start.transcript_path.as_deref(), Some(Path::new("/Users/sam/.claude/projects/-Users-sam-work-shop/85e208aa-1068-4fbc-8129-01d6d2d117d4.jsonl")));
    assert_eq!((start.cwd.as_deref(), start.subagent.is_some(), start.agent), (Some(Path::new("/Users/sam/work/shop")), false, Agent::Claude));
    assert_eq!(claude(fixture!("claude", "session_end")).kind, Kind::SessionEnded { reason: Some("prompt_input_exit".into()) });
}

#[test]
fn a_turn_of_claude_is_read_event_by_event() {
    let prompt = claude(fixture!("claude", "user_prompt_submit"));
    assert!(matches!(&prompt.kind, Kind::PromptSubmitted { prompt } if prompt.starts_with("Run the shell command")));
    let input = json!({ "command": "touch hello.txt", "description": "Create empty hello.txt in working directory" });
    assert_eq!(claude(fixture!("claude", "pre_tool_use_bash")).kind, Kind::ToolStarting { tool: "Bash".into(), input: input.clone(), tool_use_id: Some("toolu_01ABC".into()) });
    let Kind::PermissionAsked { tool, input: asked, suggestions } = claude(fixture!("claude", "permission_request_bash")).kind else {
        panic!("not a permission request");
    };
    assert_eq!((tool.as_str(), &asked, suggestions.len()), ("Bash", &input, 1));
    assert_eq!(suggestions[0]["type"], "addRules");
    assert_eq!(claude(fixture!("claude", "post_tool_use_bash")).kind, Kind::ToolDone { tool: "Bash".into(), failed: false, tool_use_id: Some("toolu_01ABC".into()) });
    assert_eq!(claude(fixture!("claude", "stop")).kind, Kind::TurnEnded { last_message: Some("done".into()), background: Some(Vec::new()) });
    assert_eq!(claude(fixture!("claude", "interrupt")).kind, Kind::Interrupted { reason: Some("permission_denied".into()) });
    assert_eq!(claude(fixture!("claude", "notification_permission")).kind, Kind::Notification { kind: "permission_prompt".into(), message: "Claude needs your permission".into() });
}

#[test]
fn a_question_of_claude_comes_as_a_permission_request() {
    let Kind::PermissionAsked { tool, input, suggestions } = claude(fixture!("claude", "permission_request_question")).kind else {
        panic!("not a permission request");
    };
    assert_eq!((tool.as_str(), suggestions.len()), ("AskUserQuestion", 0));
    assert_eq!(input["questions"][0]["options"][1]["label"], "Green");
    assert_eq!(claude(fixture!("claude", "post_tool_use_question")).kind, Kind::ToolDone { tool: "AskUserQuestion".into(), failed: false, tool_use_id: Some("toolu_016PAw".into()) });
}

#[test]
fn what_a_subagent_does_is_marked() {
    let of = |id: &str, agent_type: Option<&str>| Some(Subagent { id: id.into(), agent_type: agent_type.map(String::from), ..Subagent::default() });
    assert_eq!(claude(fixture!("claude", "pre_tool_use_subagent")).subagent, of("aa783371df11517fd", Some("Explore")));
    let start = claude(fixture!("claude", "subagent_start"));
    assert_eq!((start.kind, start.subagent), (Kind::SubagentStarted, of("aa783371df11517fd", Some("Explore"))));
    let stop = claude(fixture!("claude", "subagent_stop"));
    assert_eq!((stop.kind, stop.subagent), (Kind::SubagentStopped, of("aa783371df11517fd", Some("Explore"))));
    // One that Claude Code runs for itself has no type.
    let own = fixture!("claude", "subagent_stop").replace("\"Explore\"", "\"\"");
    assert_eq!(claude(&own).subagent, of("aa783371df11517fd", None));
}

/// A hook names a subagent by its id. What it was started for is in a file.
#[test]
fn what_a_subagent_was_started_for_goes_along() {
    let asks = fixture!("claude", "pre_tool_use_subagent");
    let meta = r#"{"agentType":"Explore","description":"Read the cart","toolUseId":"toolu_01BACK"}"#;
    let beside = "/Users/sam/.claude/projects/-Users-sam-work-shop/85e208aa-1068-4fbc-8129-01d6d2d117d4/subagents/agent-aa783371df11517fd.meta.json";
    let named = slim(asks, |path| (path == Path::new(beside)).then(|| meta.into())).unwrap();
    let of = claude(&named).subagent.unwrap();
    assert_eq!((of.name.as_deref(), of.item.as_deref(), of.agent_type.as_deref()), (Some("Read the cart"), Some("toolu_01BACK"), Some("Explore")));
    assert_eq!(claude(&slim(asks, |_| None).unwrap()), claude(asks));
    // Of the agent itself nothing is read.
    slim(fixture!("claude", "stop"), |path| panic!("{}", path.display())).unwrap();
    let odd = asks.replace("aa783371df11517fd", "../../x");
    slim(&odd, |path| panic!("{}", path.display())).unwrap();
}

#[test]
fn the_end_of_a_turn_says_who_goes_on() {
    let mut stop: Value = serde_json::from_str(fixture!("claude", "stop")).unwrap();
    stop["background_tasks"] = json!([
        { "id": "a1", "type": "subagent", "status": "running", "description": "Read the cart", "agent_type": "Explore" },
        { "id": "a2", "type": "subagent", "status": "completed", "description": "Count", "agent_type": "Explore" },
        { "id": "b1", "type": "shell", "status": "running", "description": "make" },
    ]);
    let Kind::TurnEnded { background: Some(background), .. } = claude(&stop.to_string()).kind else { panic!("not the end") };
    assert_eq!(background, [Subagent { id: "a1".into(), agent_type: Some("Explore".into()), name: Some("Read the cart".into()), item: None }]);
}

#[test]
fn an_event_that_is_not_known_keeps_its_name() {
    assert_eq!(claude(fixture!("claude", "pre_model_switch")).kind, Kind::Other("PreModelSwitch".into()));
    assert_eq!(codex(r#"{"hook_event_name":"PreCompact","session_id":"s"}"#).kind, Kind::Other("PreCompact".into()));
}

#[test]
fn the_events_of_codex_are_the_same() {
    let start = codex(fixture!("codex", "session_start"));
    assert_eq!((start.agent, &start.kind), (Agent::Codex, &Kind::SessionStart { source: "startup".into() }));
    assert!(start.transcript_path.is_some_and(|path| path.to_string_lossy().contains("/.codex/sessions/2026/12/27/rollout-")));
    assert!(matches!(codex(fixture!("codex", "user_prompt_submit")).kind, Kind::PromptSubmitted { .. }));
    assert!(matches!(codex(fixture!("codex", "pre_tool_use")).kind, Kind::ToolStarting { tool_use_id: Some(id), .. } if id == "call_Zk3"));
    let Kind::PermissionAsked { tool, input, suggestions } = codex(fixture!("codex", "permission_request")).kind else {
        panic!("not a permission request");
    };
    assert_eq!((tool.as_str(), suggestions.len()), ("Bash", 0));
    assert_eq!((&input["command"], &input["sandbox_permissions"]), (&json!("touch /Users/sam/work/shop/notes.txt"), &json!("require_escalated")));
    assert_eq!(codex(fixture!("codex", "post_tool_use")).kind, Kind::ToolDone { tool: "Bash".into(), failed: false, tool_use_id: Some("call_Zk3".into()) });
    assert_eq!(codex(fixture!("codex", "stop")).kind, Kind::TurnEnded { last_message: Some("done".into()), background: None });
    assert_eq!(codex(fixture!("codex", "interrupt")).kind, Kind::Interrupted { reason: None });
}

#[test]
fn odd_input_is_refused_or_read_as_far_as_it_goes() {
    for (json, error) in [("", ParseError::NotJson), ("{", ParseError::NotJson), ("[]", ParseError::NotAnObject), ("7", ParseError::NotAnObject), ("{}", ParseError::NoEvent), (r#"{"hook_event_name":7}"#, ParseError::NoEvent), (r#"{"hook_event_name":""}"#, ParseError::NoEvent)] {
        assert_eq!(parse(Agent::Claude, json), Err(error), "{json:?}");
    }
    // Fields of another type than expected count as absent.
    let odd = claude(r#"{"hook_event_name":"PreToolUse","session_id":7,"cwd":[],"transcript_path":null,"tool_name":{},"tool_use_id":1,"agent_id":""}"#);
    assert_eq!(odd, HookEvent { agent: Agent::Claude, session_id: String::new(), transcript_path: None, cwd: None, kind: Kind::ToolStarting { tool: String::new(), input: Value::Null, tool_use_id: None }, subagent: None, info: Info::default() });
    assert_eq!(claude(r#"{"hook_event_name":"PermissionRequest","permission_suggestions":"x"}"#).kind, Kind::PermissionAsked { tool: String::new(), input: Value::Null, suggestions: vec![] });
    assert_eq!(claude(r#"{"hook_event_name":"PostToolUseFailure","tool_name":"Bash"}"#).kind, Kind::ToolDone { tool: "Bash".into(), failed: true, tool_use_id: None });
    assert_eq!(claude(r#"{"hook_event_name":"StopFailure"}"#).kind, Kind::TurnFailed);
}

#[test]
fn an_agent_is_known_by_its_program() {
    assert_eq!((Agent::from_program("claude"), Agent::from_program("codex"), Agent::from_program("vim")), (Some(Agent::Claude), Some(Agent::Codex), None));
}

#[test]
fn an_input_is_made_short_for_the_socket() {
    let long = "x".repeat(SLIM_TEXT * 3);
    let write = json!({ "hook_event_name": "PostToolUse", "tool_name": "Write", "tool_input": { "file_path": "/a/b.txt", "content": long, "parts": [long] }, "tool_response": { "content": long } });
    let slim: Value = serde_json::from_str(&slim(&write.to_string(), |_| None).unwrap()).unwrap();
    assert!(slim.get("tool_response").is_none());
    assert_eq!(slim["tool_input"]["file_path"], "/a/b.txt");
    for cut in [&slim["tool_input"]["content"], &slim["tool_input"]["parts"][0]] {
        assert!(cut.as_str().is_some_and(|text| text.len() < SLIM_TEXT + 32 && text.ends_with(crate::text::CUT)));
    }
    // What the answer has to repeat stays whole.
    let question = json!({ "hook_event_name": "PermissionRequest", "tool_name": "AskUserQuestion", "tool_input": { "questions": [{ "question": long }] } });
    let kept: Value = serde_json::from_str(&super::slim(&question.to_string(), |_| None).unwrap()).unwrap();
    assert_eq!(kept["tool_input"]["questions"][0]["question"].as_str().map(str::len), Some(SLIM_TEXT * 3));
    assert_eq!(super::slim("[]", |_| None), Err(ParseError::NotAnObject));
}
