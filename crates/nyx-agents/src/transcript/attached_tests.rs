//! What is told of attachments and of errors, as the terminal of Claude Code 2.1.358 draws
//! them. A transcript with one of each was resumed there to see that.

use serde_json::{Value, json};

use super::notice_tests::noted;
use super::*;
use crate::hook::Agent;

/// The attachment is written with its type first, as Claude Code does it.
fn attached(kind: &str, rest: Value) -> String {
    let rest = rest.to_string();
    let rest = rest.trim_start_matches('{').trim_end_matches('}').to_string() + if rest.ends_with("}}") { "}}" } else { "" };
    format!(r#"{{"uuid":"a","isSidechain":false,"attachment":{{"type":"{kind}",{rest}}},"type":"attachment"}}"#)
}

fn told(lines: impl IntoIterator<Item = String>) -> Vec<String> {
    let mut all = Conversation::new(Agent::Claude);
    lines.into_iter().enumerate().for_each(|(at, text)| drop(all.feed(&Line { offset: at as u64, text })));
    let one = |item: &Item| match item {
        Item::Prompt { text, .. } => format!("prompt: {text}"),
        Item::Message { markdown, .. } => format!("message: {markdown}"),
        other => noted(other),
    };
    all.items().iter().map(one).collect()
}

/// The one thing that is told of an attachment, or nothing.
fn says(kind: &str, rest: Value) -> String {
    let line = attached(kind, rest);
    assert!(serde_json::from_str::<Value>(&line).is_ok(), "{line}");
    told([line]).pop().unwrap_or_default()
}

fn file(content: Value) -> String {
    says("file", json!({ "filename": "/w/a.md", "displayPath": "a.md", "z": 1, "content": content }))
}

#[test]
fn what_was_read_for_a_prompt_is_told() {
    assert_eq!(file(json!({ "type": "text", "file": { "content": "x", "numLines": 1 } })), "Info a: Read a.md (1 line) | -");
    assert_eq!(file(json!({ "type": "text", "file": { "content": "x", "numLines": 12 } })), "Info a: Read a.md (12 lines) | -");
    assert_eq!(file(json!({ "type": "notebook", "file": { "cells": [1, 2] } })), "Info a: Read a.md (2 cells) | -");
    assert_eq!(file(json!({ "type": "image", "file": {} })), "Info a: Read a.md | -");
    for path_only in [false, true] {
        assert_eq!(says("compact_file_reference", json!({ "filename": "/w/a.md", "displayPath": "a.md", "pathOnly": path_only })), "Info a: Referenced file a.md | -");
    }
    assert_eq!(says("directory", json!({ "displayPath": "src", "content": "a\nb" })), "Info a: Listed directory src/ | -");
    assert_eq!(says("invoked_skills", json!({ "skills": [{ "name": "loop", "content": "x" }, { "name": "run" }], "z": 1 })), "Info a: Skills restored (loop, run) | -");
}

#[test]
fn how_tasks_and_goals_are_is_told() {
    let task = |status: &str| says("task_status", json!({ "description": "Read the cart", "status": status }));
    assert_eq!(task("completed"), "Task a: Task \"Read the cart\" completed in background | -");
    assert_eq!(task("running"), "Task a: Task \"Read the cart\" still running in background | -");
    assert_eq!((task("failed"), task("stopped"), task("killed")), ("Task a: Task \"Read the cart\" failed | -".into(), "Task a: Task \"Read the cart\" stopped | -".into(), String::new()));
    // What it is called gives way, and not how it is.
    let long = says("task_status", json!({ "description": "word ".repeat(100), "status": "completed" }));
    assert!(long.starts_with("Task a: Task \"word word") && long.ends_with("…\" completed in background | -"), "{long}");
    assert!(long.chars().count() <= "Task a:  | -".len() + limits::NOTICE_TITLE);
    let goal = |more: Value| says("goal_status", more);
    assert_eq!(goal(json!({ "met": false, "sentinel": true })), "");
    assert_eq!(goal(json!({ "met": false, "reason": "One is left" })), "Info a: Goal not yet met… continuing | -", "the terminal does not say why");
    assert_eq!(goal(json!({ "met": true })), "Info a: Goal achieved | -");
    assert_eq!(goal(json!({ "met": false, "failed": true, "reason": "No such file" })), "Info a: Goal couldn't be achieved | No such file");
}

#[test]
fn what_hooks_say_and_decide_is_told() {
    let hook = |kind: &str, more: Value| {
        let mut rest = json!({ "hookName": "PostToolUse:Bash", "hookEvent": "PostToolUse" });
        rest.as_object_mut().unwrap().extend(more.as_object().cloned().unwrap());
        says(kind, rest)
    };
    assert_eq!(hook("hook_system_message", json!({ "content": "Formatted" })), "Info a: PostToolUse:Bash says: Formatted | -");
    assert_eq!(hook("hook_non_blocking_error", json!({ "ending": "It ended with 1", "stderr": "no node\nat x" })), "Info a: PostToolUse:Bash hook failed | It ended with 1. no node");
    assert_eq!(hook("hook_non_blocking_error", json!({ "stderr": "" })), "");
    let decides = |decision: &str| says("hook_permission_decision", json!({ "decision": decision, "hookEvent": "PermissionRequest" }));
    assert_eq!((decides("allow"), decides("deny"), decides("ask")), ("Info a: Allowed by PermissionRequest hook | -".into(), "Info a: Denied by PermissionRequest hook | -".into(), String::new()));
}

#[test]
fn what_is_for_the_agent_alone_is_not_even_parsed() {
    for kind in ["auto_mode", "auto_mode_exit", "plan_mode_exit", "edited_text_file", "hook_cancelled", "hook_success", "skill_mention", "skill_listing", "read_truncation_notice", "blocked_prompts_withdrawn"] {
        let line = attached(kind, json!({ "displayPath": "a", "content": "x", "hookName": "y" }));
        assert!(!attached::may_be(&line) && told([line]).is_empty(), "{kind}");
    }
    // What a person says of them is no attachment, and what is broken says nothing.
    assert!(!attached::may_be(r#"{"type":"user","message":{"content":"\"attachment\":{\"type\":\"file\""}}"#));
    for kind in ["file", "directory", "invoked_skills", "task_status", "hook_system_message", "hook_non_blocking_error", "hook_permission_decision"] {
        assert_eq!(says(kind, json!({ "content": 7, "skills": 7, "status": [] })), "", "{kind}");
    }
}

#[test]
fn an_error_in_the_place_of_an_answer_is_one() {
    let says = |id: &str, model: &str, text: &str, error: bool| {
        json!({ "type": "assistant", "uuid": id, "isApiErrorMessage": error, "message": { "model": model, "content": [{ "type": "text", "text": text }] } }).to_string()
    };
    let all = [
        says("a", "<synthetic>", "API Error: try again", true),
        says("b", "<synthetic>", "No response requested.", false),
        says("c", "<synthetic>", "Login first", false),
        says("d", "claude-opus-5-6", "No response requested.", false),
        says("e", "<synthetic>", "", true),
    ];
    assert_eq!(told(all), ["Error a: API Error: try again | -", "message: Login first", "message: No response requested."]);
    let error = Item::Notice(Notice { id: "a".into(), kind: NoticeKind::Error, title: None, text: None });
    assert!(!error.is_note(), "it is not passed over");
}

#[test]
fn words_in_a_block_are_a_prompt_and_what_is_meta_is_not() {
    let user = |content: Value, meta: bool| json!({ "type": "user", "uuid": "u", "isMeta": meta, "message": { "role": "user", "content": content } }).to_string();
    assert_eq!(told([user(json!([{ "type": "text", "text": "Go on" }]), false), user(json!("[Your previous turn ended]"), true)]), ["prompt: Go on"]);
    for kind in [json!({ "type": "pr-link", "prNumber": 7 }), json!({ "type": "custom-title", "customTitle": "x" }), json!({ "type": "continued-in" }), json!({ "type": "declined-call", "call": {} })] {
        assert!(told([kind.to_string()]).is_empty());
    }
}
