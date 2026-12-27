use std::path::Path;

use serde_json::{Value, json};

use super::fallback::HOOK_LEAD;
use super::*;
use crate::hook::parse;

macro_rules! hook {
    ($agent:literal, $name:literal) => {
        include_str!(concat!("../../tests/fixtures/hooks/", $agent, "/", $name, ".json"))
    };
}

fn claude() -> AgentState {
    AgentState::new(Agent::Claude, 0)
}

fn say(state: &mut AgentState, json: &str, now: Millis) -> Changed {
    state.apply(&parse(state.agent, json).expect("a hook input"), now)
}

/// An event of session `s`, with `more` fields.
fn event(name: &str, more: Value) -> String {
    let mut input = json!({ "hook_event_name": name, "session_id": "s", "transcript_path": "/t/s.jsonl", "cwd": "/work" });
    input.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap_or_default());
    input.to_string()
}

fn working(activity: &str) -> Status {
    Status::Working { activity: Some(activity.into()) }
}

const BUSY: Status = Status::Working { activity: None };

#[test]
fn a_turn_of_claude_goes_through_its_statuses() {
    let mut state = claude();
    let changed = say(&mut state, hook!("claude", "session_start"), 10);
    assert_eq!((changed, &state.status), (Changed { status: false, ask: false, session: true }, &Status::Idle));
    let session = state.session.clone().expect("bound");
    assert_eq!(session.session_id, "85e208aa-1068-4fbc-8129-01d6d2d117d4");
    assert!(session.transcript_path.is_some());

    assert_eq!(say(&mut state, hook!("claude", "user_prompt_submit"), 20), Changed { status: true, ..Changed::default() });
    assert_eq!((&state.status, state.since), (&BUSY, 20));
    say(&mut state, hook!("claude", "pre_tool_use_bash"), 30);
    assert_eq!((&state.status, state.since), (&working("Running touch hello.txt"), 20), "since when it works, not since this tool");

    assert_eq!(say(&mut state, hook!("claude", "permission_request_bash"), 40), Changed { status: true, ask: true, session: false });
    let ask = state.ask.clone().expect("asked");
    assert_eq!((state.status.clone(), state.since, ask.id.as_str(), ask.question.as_str(), ask.needs_terminal), (Status::Waiting, 40, "toolu_01ABC", "Run this command?", false));
    assert_eq!(ask.kind, AskKind::Permission { tool: "Bash".into(), command: Some("touch hello.txt".into()), folder: Some("/Users/sam/work/shop".into()), risky: false, note: Some("Create empty hello.txt in working directory".into()) });
    // After six seconds Claude Code also notifies: nothing new.
    assert!(!say(&mut state, hook!("claude", "notification_permission"), 46).any());

    assert_eq!(say(&mut state, hook!("claude", "post_tool_use_bash"), 50), Changed { status: true, ask: true, session: false });
    assert_eq!((&state.status, &state.ask), (&BUSY, &None));
    say(&mut state, hook!("claude", "stop"), 60);
    assert_eq!((&state.status, state.last_message.as_deref(), state.since), (&Status::Finished, Some("done"), 60));
    // One that Claude Code runs for itself stops after the turn.
    assert!(!say(&mut state, hook!("claude", "subagent_stop"), 61).any());
    say(&mut state, hook!("claude", "session_end"), 70);
    assert_eq!(state.status, Status::Stopped);
}

#[test]
fn a_no_at_the_mac_ends_the_wait() {
    let mut state = claude();
    say(&mut state, hook!("claude", "pre_tool_use_bash"), 1);
    say(&mut state, hook!("claude", "permission_request_bash"), 2);
    assert_eq!(say(&mut state, hook!("claude", "interrupt"), 3), Changed { status: true, ask: true, session: false });
    assert_eq!((&state.status, &state.ask), (&Status::Idle, &None));
    say(&mut state, &event("StopFailure", json!({})), 4);
    assert_eq!(state.status, Status::Idle);
}

#[test]
fn a_question_is_a_choice() {
    let mut state = claude();
    say(&mut state, hook!("claude", "pre_tool_use_question"), 1);
    say(&mut state, hook!("claude", "permission_request_question"), 2);
    let ask = state.ask.clone().expect("asked");
    let option = |label: &str, note: &str| Choice { label: label.into(), note: Some(note.into()) };
    assert_eq!((ask.id.as_str(), ask.question.as_str(), ask.needs_terminal, ask.tool()), ("toolu_016PAw", "Which color do you want?", false, "AskUserQuestion"));
    assert_eq!(ask.kind, AskKind::Choice { options: vec![option("Red", "Choose red"), option("Green", "Choose green"), option("Blue", "Choose blue")] });
    say(&mut state, hook!("claude", "post_tool_use_question"), 3);
    assert_eq!((&state.status, &state.ask), (&BUSY, &None));
}

#[test]
fn what_cannot_be_answered_from_afar_says_so() {
    let ask = |input: Value| {
        let mut state = claude();
        say(&mut state, &event("PermissionRequest", json!({ "tool_name": "AskUserQuestion", "tool_input": input })), 1);
        state.ask.expect("asked")
    };
    let one = json!({ "question": "Which?", "options": [{ "label": "A" }, { "label": "B" }] });
    assert!(!ask(json!({ "questions": [one] })).needs_terminal);
    assert!(ask(json!({ "questions": [one, one] })).needs_terminal, "several questions");
    assert!(ask(json!({ "questions": [{ "question": "Which?", "multiSelect": true, "options": [{ "label": "A" }] }] })).needs_terminal, "several answers");
    assert!(ask(json!({ "questions": [{ "question": "Which?", "options": [{ "label": "A" }, {}] }] })).needs_terminal, "an option without a label");
    // One that cannot be read is still asked.
    for odd in [json!(null), json!({}), json!({ "questions": [] }), json!({ "questions": [{ "options": [] }] }), json!({ "questions": "x" })] {
        let ask = ask(odd.clone());
        assert!(ask.needs_terminal && matches!(ask.kind, AskKind::Permission { .. }), "{odd}");
    }
}

#[test]
fn an_ask_without_a_call_gets_a_number() {
    let mut state = claude();
    let asked = event("PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "sudo ls" } }));
    say(&mut state, &asked, 1);
    let first = state.ask.clone().expect("asked");
    assert_eq!(first.id, "s#1");
    assert!(matches!(first.kind, AskKind::Permission { risky: true, .. }));
    // Done, by its tool: the id of the call says nothing of it.
    say(&mut state, &event("PostToolUse", json!({ "tool_name": "Bash", "tool_use_id": "toolu_9" })), 2);
    assert_eq!((&state.status, &state.ask), (&BUSY, &None));
    say(&mut state, &asked, 3);
    assert_eq!(state.ask.as_ref().map(|ask| ask.id.as_str()), Some("s#2"), "never the id of an earlier ask");
}

#[test]
fn asks_wait_in_line_and_each_is_cleared_by_its_own_call() {
    let mut state = claude();
    let call = |name: &str, id: &str, tool: &str, command: &str| event(name, json!({ "tool_name": tool, "tool_use_id": id, "tool_input": { "command": command } }));
    for (id, command) in [("a", "ls"), ("b", "ls"), ("c", "pwd")] {
        say(&mut state, &call("PreToolUse", id, "Bash", command), 1);
    }
    for command in ["ls", "ls", "pwd"] {
        say(&mut state, &event("PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": command } })), 2);
    }
    let ids = |state: &AgentState| state.asks().map(|ask| ask.id.clone()).collect::<Vec<_>>();
    assert_eq!(ids(&state), ["b", "a", "c"], "two calls alike get an id each");
    // A tool that needed no permission ends: nothing is answered by that.
    assert!(!say(&mut state, &call("PostToolUse", "r", "Read", ""), 3).any());
    assert_eq!(say(&mut state, &call("PostToolUse", "a", "Bash", "ls"), 4), Changed::default(), "the first ask is the same");
    assert_eq!((ids(&state), &state.status), (vec!["b".to_string(), "c".to_string()], &Status::Waiting));
    assert_eq!(say(&mut state, &call("PostToolUse", "b", "Bash", "ls"), 5), Changed { ask: true, ..Changed::default() });
    assert_eq!(state.withdraw("c", 6), Changed { status: true, ask: true, session: false });
    assert!(!state.withdraw("c", 7).any());
    assert_eq!(state.status, BUSY);
}

#[test]
fn a_subagent_changes_nothing_but_what_is_asked() {
    let mut state = claude();
    say(&mut state, &event("UserPromptSubmit", json!({ "prompt": "go" })), 1);
    let of_subagent = |name: &str, more: Value| {
        let mut all = json!({ "agent_id": "a1", "agent_type": "Explore" });
        all.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
        event(name, all)
    };
    let read = json!({ "tool_name": "Read", "tool_use_id": "r", "tool_input": { "file_path": "/work/a.rs" } });
    for name in ["PreToolUse", "PostToolUse", "Stop", "SessionEnd", "UserPromptSubmit", "Interrupt", "SessionStart"] {
        assert!(!say(&mut state, &of_subagent(name, read.clone()), 2).any(), "{name}");
    }
    assert_eq!(state.status, BUSY);
    // It asks the person all the same.
    let bash = json!({ "tool_name": "Bash", "tool_use_id": "b", "tool_input": { "command": "make" } });
    say(&mut state, &of_subagent("PreToolUse", bash.clone()), 3);
    assert_eq!(say(&mut state, &of_subagent("PermissionRequest", bash.clone()), 4), Changed { status: true, ask: true, session: false });
    assert_eq!(state.ask.as_ref().map(|ask| ask.id.as_str()), Some("b"));
    say(&mut state, &of_subagent("PostToolUse", bash), 5);
    assert_eq!((&state.status, &state.ask), (&BUSY, &None));
}

#[test]
fn a_session_is_bound_anew_when_it_changes() {
    let mut state = claude();
    say(&mut state, &event("SessionStart", json!({ "source": "startup" })), 1);
    say(&mut state, &event("UserPromptSubmit", json!({})), 2);
    // Its context is made shorter in the middle of a turn: it works on.
    assert!(!say(&mut state, &event("SessionStart", json!({ "source": "compact" })), 3).any());
    let other = json!({ "hook_event_name": "SessionStart", "source": "clear", "session_id": "t", "transcript_path": "/t/t.jsonl" }).to_string();
    assert_eq!(say(&mut state, &other, 4), Changed { status: true, ask: false, session: true });
    assert_eq!(state.session, Some(SessionRef { session_id: "t".into(), transcript_path: Some("/t/t.jsonl".into()) }));
    // Hooks that were set up while it ran: the first event binds.
    let mut late = claude();
    assert!(say(&mut late, &event("PostToolUse", json!({ "tool_name": "Read" })), 1).session);
    assert_eq!((late.status, late.session.map(|s| s.session_id)), (BUSY, Some("s".into())));
    // An event that names no session leaves the one that is bound.
    assert!(!say(&mut state, r#"{"hook_event_name":"PreCompact"}"#, 5).any());
    assert!(state.session.is_some());
}

#[test]
fn a_notification_tells_of_a_wait_no_hook_told_of() {
    let mut state = claude();
    say(&mut state, &event("UserPromptSubmit", json!({})), 1);
    assert!(!say(&mut state, &event("Notification", json!({ "notification_type": "idle_prompt", "message": "Claude is waiting" })), 2).any());
    say(&mut state, hook!("claude", "notification_permission"), 3);
    assert_eq!((&state.status, &state.ask, state.waiting_for.as_deref()), (&Status::Waiting, &None, Some("Claude needs your permission")));
    say(&mut state, &event("PostToolUse", json!({ "tool_name": "Bash" })), 4);
    assert_eq!((&state.status, &state.waiting_for), (&BUSY, &None));
}

#[test]
fn codex_asks_with_what_it_says_of_the_command() {
    let mut state = AgentState::new(Agent::Codex, 0);
    for name in ["session_start", "user_prompt_submit", "pre_tool_use"] {
        let json = match name {
            "session_start" => hook!("codex", "session_start"),
            "user_prompt_submit" => hook!("codex", "user_prompt_submit"),
            _ => hook!("codex", "pre_tool_use"),
        };
        say(&mut state, json, 1);
    }
    assert_eq!(state.status, working("Running touch /Users/sam/work/shop/notes.txt"));
    say(&mut state, hook!("codex", "permission_request"), 2);
    let ask = state.ask.clone().expect("asked");
    // What it asks has more in it than what it started: a number, then.
    assert_eq!(ask.id, "01a2b575-1854-7242-ad66-565cf96c685f#1");
    assert_eq!(ask.kind, AskKind::Permission { tool: "Bash".into(), command: Some("touch /Users/sam/work/shop/notes.txt".into()), folder: Some(Path::new("/Users/sam/work/shop").into()), risky: false, note: Some("Allow the requested touch command?".into()) });
    say(&mut state, hook!("codex", "post_tool_use"), 3);
    assert_eq!((&state.status, &state.ask), (&BUSY, &None));
    say(&mut state, hook!("codex", "stop"), 4);
    assert_eq!(state.status, Status::Finished);
    say(&mut state, hook!("codex", "interrupt"), 5);
    assert_eq!(state.status, Status::Idle);
}

#[test]
fn what_is_asked_is_put_in_words() {
    let ask = |tool: &str, input: Value| {
        let mut state = claude();
        say(&mut state, &event("PermissionRequest", json!({ "tool_name": tool, "tool_input": input })), 1);
        let ask = state.ask.expect("asked");
        (ask.question, ask.needs_terminal)
    };
    assert_eq!(ask("Edit", json!({ "file_path": "/work/src/timeout.ts" })), ("Edit timeout.ts?".into(), false));
    assert_eq!(ask("Write", json!({ "file_path": "/work/notes.md" })), ("Write notes.md?".into(), false));
    assert_eq!(ask("apply_patch", json!({ "command": "*** Begin Patch" })), ("Apply this change to the files?".into(), false));
    assert_eq!(ask("ExitPlanMode", json!({ "plan": "1. Do it" })), ("Go ahead with this plan?".into(), false));
    assert_eq!(ask("mcp__db__query", json!({ "sql": "select 1" })), ("Allow mcp__db__query?".into(), false));
    assert_eq!(ask("", Value::Null), ("Allow this?".into(), false));
    assert!(ask("request_user_input_async", json!({})).1);
}

#[test]
fn the_program_ending_stops_it() {
    let mut state = claude();
    say(&mut state, hook!("claude", "permission_request_bash"), 1);
    assert_eq!(state.ended(2), Changed { status: true, ask: true, session: false });
    assert_eq!((&state.status, &state.ask, state.since), (&Status::Stopped, &None, 2));
}

// ----- what is seen from outside -----

fn file(status: &str, waiting_for: Option<&str>, at: Millis) -> String {
    json!({ "pid": 7, "sessionId": "s", "cwd": "/work", "status": status, "waitingFor": waiting_for, "statusUpdatedAt": at, "updatedAt": at, "kind": "interactive" }).to_string()
}

#[test]
fn without_hooks_the_session_file_is_the_state() {
    let mut state = claude();
    assert_eq!(state.apply_session_file(&file("busy", None, 100), 150), Changed { status: true, ask: false, session: true });
    assert_eq!((&state.status, state.since), (&BUSY, 150));
    assert_eq!(state.session, Some(SessionRef { session_id: "s".into(), transcript_path: None }));
    state.apply_session_file(&file("waiting", Some("permission prompt"), 200), 250);
    assert_eq!((&state.status, &state.ask, state.waiting_for.as_deref()), (&Status::Waiting, &None, Some("permission prompt")));
    assert!(!state.apply_session_file(&file("waiting", Some("permission prompt"), 200), 300).any());
    state.apply_session_file(&file("idle", None, 400), 450);
    assert_eq!((&state.status, &state.waiting_for), (&Status::Idle, &None));
    for odd in ["", "[]", "{}", r#"{"status":7}"#, r#"{"status":"napping"}"#] {
        assert!(!state.apply_session_file(odd, 500).any(), "{odd}");
    }
    // A file that says nothing of when counts as of now.
    assert!(state.apply_session_file(r#"{"status":"busy"}"#, 600).status);
}

#[test]
fn a_hook_goes_before_what_is_seen() {
    let mut state = claude();
    say(&mut state, &event("PreToolUse", json!({ "tool_name": "Bash", "tool_use_id": "b", "tool_input": { "command": "make" } })), 1_000);
    say(&mut state, &event("PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "make" } })), 1_000);
    // Older than the hook, or as good as at the same time: the hook stands.
    for at in [900, 1_000, 1_000 + HOOK_LEAD] {
        assert!(!state.apply_session_file(&file("busy", None, at), 5_000).any(), "{at}");
    }
    // It waits, as the hook said: what the hook told of that is kept.
    assert!(!state.apply_session_file(&file("waiting", Some("permission prompt"), 1_300), 5_000).any());
    assert_eq!(state.ask.as_ref().map(|ask| ask.id.as_str()), Some("b"));
    // Later than the hook: the person answered at the Mac, and a long command runs.
    assert_eq!(state.apply_session_file(&file("busy", None, 1_000 + HOOK_LEAD + 1), 5_000), Changed { status: true, ask: true, session: false });
    assert_eq!((&state.status, &state.ask), (&BUSY, &None));
    // The next hook is believed again, whatever was seen.
    say(&mut state, &event("Stop", json!({ "last_assistant_message": "made" })), 6_000);
    assert!(!state.apply_session_file(&file("idle", None, 6_900), 7_000).any(), "a turn that ended is not one that was stopped");
    assert_eq!((&state.status, state.last_message.as_deref()), (&Status::Finished, Some("made")));
}

#[test]
fn what_is_seen_keeps_what_a_hook_said_of_the_same_status() {
    let mut state = claude();
    say(&mut state, &event("PreToolUse", json!({ "tool_name": "Bash", "tool_use_id": "b", "tool_input": { "command": "make" } })), 1_000);
    assert!(!state.apply_session_file(&file("busy", None, 2_000), 2_000).any());
    assert_eq!(state.status, working("Running make"));
    // Another session in the file is bound once the hooks are silent.
    let other = json!({ "sessionId": "t", "status": "busy", "statusUpdatedAt": 3_000 }).to_string();
    assert_eq!(state.apply_session_file(&other, 3_000), Changed { session: true, ..Changed::default() });
}

#[test]
fn codex_says_its_status_in_its_terminal() {
    let mut state = AgentState::new(Agent::Codex, 0);
    assert!(!state.apply_osc7501("state=idle:app=codex", 10).any());
    assert!(state.apply_osc7501("7501;state=working:app=codex", 20).status);
    assert_eq!(state.status, BUSY);
    state.apply_osc7501("state=blocked:app=codex:kind=permission", 30);
    assert_eq!((&state.status, state.waiting_for.as_deref(), state.since), (&Status::Waiting, Some("permission"), 30));
    state.apply_osc7501("state=working:app=codex", 40);
    state.apply_osc7501("state=done:app=codex", 50);
    assert_eq!((&state.status, state.since), (&Status::Finished, 50));
    assert!(!state.apply_osc7501("state=idle:app=codex", 60).any(), "a turn that ended is not one that was stopped");
    for odd in ["", "?", "state=clear", "state=working:app=claude", "working", "state=:app=codex", "state=napping:app=codex"] {
        assert!(!state.apply_osc7501(odd, 70).any(), "{odd}");
    }
    // Right after a hook, what the terminal says may be older than it.
    say(&mut state, hook!("codex", "permission_request"), 1_000);
    assert!(!state.apply_osc7501("state=working:app=codex", 1_100).any());
    assert!(!state.apply_osc7501("state=blocked:app=codex:kind=permission", 1_200).any());
    assert!(state.ask.is_some());
    assert_eq!(state.apply_osc7501("state=working:app=codex", 2_000), Changed { status: true, ask: true, session: false });
    // A program that ended and is seen again is there.
    state.ended(3_000);
    assert!(state.apply_osc7501("state=idle:app=codex", 4_000).status);
    assert_eq!(state.status, Status::Idle);
}
