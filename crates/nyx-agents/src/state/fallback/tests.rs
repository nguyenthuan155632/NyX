use serde_json::{Value, json};

use super::*;
use crate::hook::{Agent, parse};
use crate::state::Status;

macro_rules! hook {
    ($agent:literal, $name:literal) => {
        include_str!(concat!("../../../tests/fixtures/hooks/", $agent, "/", $name, ".json"))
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

fn file(status: &str, waiting_for: Option<&str>, at: Millis) -> String {
    json!({ "pid": 7, "sessionId": "s", "cwd": "/work", "status": status, "waitingFor": waiting_for, "statusUpdatedAt": at, "updatedAt": at, "kind": "interactive" }).to_string()
}

#[test]
fn without_hooks_the_session_file_is_the_state() {
    let mut state = claude();
    assert_eq!(state.apply_session_file(&file("busy", None, 100), 150), Changed { status: true, ask: false, session: true, info: false, subs: false });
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
    assert_eq!(state.apply_session_file(&file("busy", None, 1_000 + HOOK_LEAD + 1), 5_000), Changed { status: true, ask: true, session: false, info: false, subs: false });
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
    assert_eq!(state.apply_osc7501("state=working:app=codex", 2_000), Changed { status: true, ask: true, session: false, info: false, subs: false });
    // A program that ended and is seen again is there.
    state.ended(3_000);
    assert!(state.apply_osc7501("state=idle:app=codex", 4_000).status);
    assert_eq!(state.status, Status::Idle);
}

fn shown(session: &str, works: Option<bool>) -> Shown {
    Shown { session_id: session.into(), transcript_path: None, cwd: Some("/work".into()), works }
}

#[test]
fn the_status_line_of_codex_says_which_session_there_is_before_a_hook_does() {
    let mut state = AgentState::new(Agent::Codex, 0);
    assert!(state.shown(&shown("s", Some(false)), 10).session);
    assert_eq!((&state.status, state.info.cwd.as_deref()), (&Status::Idle, Some("/work".as_ref())));
    assert_eq!(state.session, Some(SessionRef { session_id: "s".into(), transcript_path: None }));
    assert!(!state.shown(&shown("s", None), 20).any());
    assert!(state.shown(&shown("s", Some(true)), 30).status);
    assert_eq!(state.status, BUSY);
    // Its transcript is written by now, and is not forgotten when it is not told again.
    let written = Shown { transcript_path: Some("/t/s.jsonl".into()), ..shown("s", None) };
    assert_eq!(state.shown(&written, 40), Changed { session: true, ..Changed::default() });
    assert!(!state.shown(&shown("s", None), 50).any());
    assert!(state.shown(&shown("s", Some(false)), 60).status);
    assert_eq!(state.status, Status::Idle);
}

#[test]
fn the_status_line_takes_nothing_from_what_the_hooks_said() {
    let mut state = AgentState::new(Agent::Codex, 0);
    say(&mut state, &event("PermissionRequest", json!({ "tool_name": "Bash", "tool_input": { "command": "make" } })), 1_000);
    // It works, says the status line, which does not know that it asks.
    assert!(!state.shown(&Shown { cwd: None, ..shown("s", Some(true)) }, 5_000).any());
    assert!(state.ask.is_some());
    say(&mut state, &event("Stop", json!({ "last_assistant_message": "made" })), 6_000);
    // On its way since before the turn ended.
    assert!(!state.shown(&shown("s", Some(true)), 6_000 + HOOK_LEAD).any());
    assert!(!state.shown(&shown("s", Some(false)), 7_000).any(), "a turn that ended is not one that was stopped");
    assert_eq!((&state.status, state.last_message.as_deref()), (&Status::Finished, Some("made")));
    // `/new`: right after a hook too, as that was of the session before.
    assert!(state.shown(&shown("t", Some(true)), 7_001).session);
    assert_eq!((&state.status, &state.last_message), (&BUSY, &None));
    assert_eq!(state.session, Some(SessionRef { session_id: "t".into(), transcript_path: None }));
}

#[test]
fn a_dialog_that_closed_while_a_command_runs_in_the_background_is_waited_for_no_more() {
    let mut state = claude();
    state.apply_session_file(&file("waiting", Some("dialog open"), 100), 150);
    assert_eq!((&state.status, state.waiting_for.as_deref()), (&Status::Waiting, Some("dialog open")));
    assert!(state.apply_session_file(&file("shell", None, 200), 250).status);
    assert_eq!((&state.status, state.waiting_for.as_deref()), (&Status::Idle, None));
}
