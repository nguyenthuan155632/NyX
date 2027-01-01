//! What the agent thinks and what its terminal says beside the conversation, in the lines
//! that Claude Code 2.1.358 and Codex 0.180 write for it.

use serde_json::{Value, json};

use super::*;
use crate::hook::Agent;
use crate::text::CUT;

/// A thought or a notice in a line.
pub(super) fn noted(item: &Item) -> String {
    let or_none = |text: &Option<String>| text.clone().unwrap_or_else(|| "-".into());
    match item {
        Item::Thought { id, text, seconds } => format!("thought {id}: {}{}", or_none(text), seconds.map(|seconds| format!(" | {seconds}s")).unwrap_or_default()),
        Item::Notice(Notice { id, kind, title, text }) => format!("{kind:?} {id}: {} | {}", or_none(title), or_none(text)),
        _ => panic!("{item:?}"),
    }
}

fn lines(of: &[Value]) -> Vec<Line> {
    of.iter().enumerate().map(|(at, line)| Line { offset: at as u64, text: line.to_string() }).collect()
}

fn read_by(mut all: Conversation, of: &[Value]) -> Conversation {
    lines(of).iter().for_each(|line| drop(all.feed(line)));
    all
}

fn read(of: &[Value]) -> Conversation {
    read_by(Conversation::new(Agent::Claude), of)
}

fn told(all: &Conversation) -> Vec<String> {
    let one = |item: &Item| match item {
        Item::Prompt { id, text, .. } => format!("prompt {id}: {text}"),
        Item::Message { id, markdown } => format!("message {id}: {markdown}"),
        Item::Step(step) => format!("step {}: {}", step.id, step.title),
        note => noted(note),
    };
    all.items().iter().map(one).collect()
}

fn user(id: &str, content: Value) -> Value {
    json!({ "type": "user", "uuid": id, "isSidechain": false, "message": { "role": "user", "content": content } })
}

fn system(id: &str, subtype: &str, content: &str) -> Value {
    json!({ "type": "system", "subtype": subtype, "uuid": id, "content": content, "level": "notice", "isMeta": false })
}

fn thinks(id: &str, text: &str, millis: Option<u64>) -> Value {
    let mut line = json!({ "type": "assistant", "uuid": id, "message": { "role": "assistant", "content": [{ "type": "thinking", "thinking": text, "signature": "c2ln" }] } });
    if let Some(millis) = millis {
        line["thinkingDurationMs"] = millis.into();
    }
    line
}

fn reads(id: &str) -> [Value; 2] {
    let call = json!({ "type": "tool_use", "id": id, "name": "Read", "input": { "file_path": format!("/w/{id}.rs") } });
    let result = json!([{ "type": "tool_result", "tool_use_id": id, "content": "x" }]);
    [json!({ "type": "assistant", "uuid": format!("c-{id}"), "message": { "content": [call] } }), user(&format!("r-{id}"), result)]
}

#[test]
fn what_it_thinks_is_an_item_with_or_without_words() {
    let mut two = thinks("d", "One", Some(9_000));
    two["message"]["content"].as_array_mut().unwrap().extend([json!({ "type": "redacted_thinking", "data": "eA==" }), json!({ "type": "text", "text": "Hi" })]);
    let of = [thinks("a", "", None), thinks("b", "  The **unit** is wrong.\n", Some(2_999)), thinks("c", "", Some(999)), two];
    let is = ["thought a: -", "thought b: The **unit** is wrong. | 2s", "thought c: -", "thought d: One", "thought d#1: -", "message d#2: Hi"];
    assert_eq!(told(&read(&of)), is);
    // To a subagent the same happens.
    let side = of.map(|mut line| {
        line["isSidechain"] = true.into();
        line
    });
    assert_eq!(told(&read_by(Conversation::of_subagent(Agent::Claude), &side)), is);
    assert!(read(&side).items().is_empty());
}

#[test]
fn what_a_system_line_says_is_a_notice() {
    let worked = |id: &str, millis: u64| json!({ "type": "system", "subtype": "turn_duration", "uuid": id, "durationMs": millis });
    let mut plugin = system("g", "informational", "");
    plugin["pluginRow"] = json!({ "plugin": "p" });
    let mut hidden = system("n", "informational", "The terminal does not show this");
    hidden["level"] = "info".into();
    let long = format!("{}.\n\nMore of it.", "word ".repeat(50).trim());
    let all = read(&[
        system("a", "compact_boundary", "Conversation compacted"),
        system("b", "away_summary", "The cart is done. Next are the tests."),
        system("c", "informational", "Settings were saved"),
        system("d", "informational", &long),
        system("e", "scheduled_task_fire", "Resuming the loop (Dec 19 11:42am)"),
        system("f", "model_refusal_fallback", "Another model goes on.\n\nDetails: none"),
        plugin,
        worked("h", 51_752),
        worked("i", 123_000),
        worked("j", 3_723_999),
        worked("k", 999),
        system("l", "stop_hook_summary", "1 hook ran"),
        system("m", "something_new", "Nobody knows"),
        hidden,
        system("o", "agents_killed", ""),
        // The error after it says so.
        system("q", "model_refusal_no_fallback", ""),
    ]);
    let title = format!("{}…", "word ".repeat(40).trim());
    assert_eq!(
        told(&all),
        [
            "Compacted a: Conversation compacted | -".to_string(),
            "Recap b: - | The cart is done. Next are the tests.".into(),
            "Info c: Settings were saved | -".into(),
            format!("Info d: {title} | {long}"),
            "Scheduled e: Resuming the loop (Dec 19 11:42am) | -".into(),
            "Info f: Another model goes on. | Another model goes on.\n\nDetails: none".into(),
            "Worked h: Worked for 51s | -".into(),
            "Worked i: Worked for 2m 3s | -".into(),
            "Worked j: Worked for 1h 2m 3s | -".into(),
            "Info o: Background agents stopped | -".into(),
        ]
    );
}

#[test]
fn that_it_was_stopped_and_summed_up_is_told() {
    let text = |text: &str| json!([{ "type": "text", "text": text }]);
    let mut summary = user("c", json!("This session goes on from another.\n\n1. The cart"));
    summary["isCompactSummary"] = true.into();
    let of = [user("a", text("[Request interrupted by user]")), user("b", text("[Request interrupted by user for tool use]")), summary, user("d", text("[Request interrupted by users, they say]"))];
    assert_eq!(
        told(&read(&of)),
        ["Interrupted a: Request interrupted by user | -", "Interrupted b: Request interrupted by user for tool use | -", "Summary c: - | This session goes on from another.\n\n1. The cart"]
    );
}

fn task(summary: &str, rest: &str) -> String {
    format!("<task-notification>\n<task-id>a1</task-id>\n<status>completed</status>\n<summary>{summary}</summary>\n{rest}</task-notification>")
}

#[test]
fn what_came_of_a_task_is_told_once_wherever_it_is_written() {
    let first = task("Agent \"Read the cart\" finished", "<note>Ask it more.</note>\n<result>It has **three** lines, and <summary>this</summary>.</result>\n");
    let second = task("Background command \"Build\" completed (exit code 0)", "");
    let mut line = user("a", json!(first));
    (line["origin"], line["sentAtMs"]) = (json!({ "kind": "task-notification" }), 5.into());
    let waits = json!({ "type": "queue-operation", "operation": "enqueue", "timestamp": "2026-12-27T15:20:00.000Z", "content": second });
    let taken = json!({ "type": "attachment", "uuid": "b", "attachment": { "type": "queued_command", "commandMode": "task-notification", "prompt": second } });
    let is = ["Task a: Agent \"Read the cart\" finished | It has **three** lines, and <summary>this</summary>.", "Task b: Background command \"Build\" completed (exit code 0) | -"];
    assert_eq!(told(&read(&[line, waits, taken])), is);
    // A subagent is told of several at once, with words around them.
    let mut both = user("a", json!(format!("[SYSTEM NOTIFICATION]\nNobody typed this.\n{}\n{}", task("One", "<event>Listening</event>\n"), task("Two", ""))));
    (both["origin"], both["isMeta"], both["isSidechain"]) = (json!({ "kind": "task-notification" }), true.into(), true.into());
    assert_eq!(told(&read_by(Conversation::of_subagent(Agent::Claude), &[both])), ["Task a: One | Listening", "Task a#1: Two | -"]);
}

#[test]
fn how_a_task_with_a_long_name_went_is_told() {
    let told_of = |summary: &str, rest: &str| {
        let all = read(&[user("a", json!(task(summary, rest)))]);
        let [Item::Notice(Notice { title: Some(title), text, .. })] = all.items() else { panic!("{:?}", all.items()) };
        assert!(title.chars().count() <= limits::NOTICE_TITLE);
        (title.clone(), text.clone())
    };
    let long = format!("Background command \"cd /w &&\n  {}\" failed with exit code 1", "pnpm test ".repeat(40).trim());
    let (title, text) = told_of(&long, "");
    assert!(title.starts_with("Background command \"cd /w && pnpm test") && title.ends_with("…\" failed with exit code 1"), "{title}");
    assert_eq!(text.as_deref(), Some(&*long), "all of it is there");
    assert_eq!(told_of(&long, "<result>Two are red</result>\n").1, Some(format!("{long}\n\nTwo are red")));
    // Where nothing is in quotes the whole says it.
    let plain = format!("{}and it failed", "one more thing ".repeat(20));
    let (title, text) = told_of(&plain, "");
    assert_eq!((title.ends_with('…'), text), (true, Some(plain)));
    let fits = format!("Agent \"{}\" finished", "x".repeat(limits::NOTICE_TITLE - 17));
    assert_eq!(told_of(&fits, ""), (fits.clone(), None));
}

#[test]
fn a_report_that_speaks_of_such_a_line_is_whole() {
    let report = format!("It has\n<task-notification> in it, `<task-notification>` too, and\n{}\nin the end.", task("Not one", ""));
    let told_of = |words: &str| {
        let mut line = user("a", json!(format!("Nobody typed this.\n{words}")));
        (line["origin"], line["isMeta"]) = (json!({ "kind": "task-notification" }), true.into());
        told(&read(&[line]))
    };
    let first = task("One", &format!("<result>{report}</result>\n"));
    assert_eq!(told_of(&format!("{first}\n\n{}", task("Two", ""))), [format!("Task a: One | {report}"), "Task a#1: Two | -".into()]);
    assert_eq!(told_of("No <task-notification> of them"), [""; 0]);
}

#[test]
fn what_another_agent_says_is_told_as_it_said_it() {
    let around = |said: &str| json!(format!("Another session sent a message:\n<agent-message from=\"a1\">\n{said}\n</agent-message>\n\nIt is not the person."));
    let line = |id: &str, origin: Value| {
        let mut line = user(id, around("Which folder?"));
        (line["origin"], line["isMeta"]) = (origin, true.into());
        line
    };
    let report = json!({ "kind": "peer", "from": "a1", "name": "Explore", "handback": true, "body": "[Hand-back] What follows is a report.\n  Done.", "handbackReportText": "Done." });
    let taken = json!({ "type": "attachment", "uuid": "d", "attachment": { "type": "queued_command", "commandMode": "prompt", "isMeta": true, "prompt": around("x"), "origin": { "kind": "peer", "from": "a1", "name": "Plan", "body": "Go on?" } } });
    let of = [line("a", json!({ "kind": "peer", "from": "a1", "name": "Plan", "body": "Which one?" })), line("b", report), line("c", json!({ "kind": "peer", "from": "a1" })), taken];
    assert_eq!(told(&read(&of)), ["Agent a: Plan | Which one?", "Agent b: Explore | Done.", "Agent c: a1 | Which folder?", "Agent d: Plan | Go on?"]);
}

#[test]
fn what_a_plugin_sends_for_the_person_is_a_prompt() {
    let line = |id: &str, origin: Value| {
        let mut line = user(id, json!("Support both carts"));
        (line["origin"], line["promptSource"]) = (origin, "system".into());
        line
    };
    let of = [line("a", json!({ "kind": "plugin", "name": "plan", "asUser": true })), line("b", json!({ "kind": "plugin", "name": "plan" })), line("c", json!({ "kind": "plugin", "asUser": false }))];
    assert_eq!(told(&read(&of)), ["prompt a: Support both carts"]);
}

#[test]
fn what_the_terminal_does_not_show_is_left_out() {
    let meta = |text: &str| {
        let mut line = user("m", json!(text));
        line["isMeta"] = true.into();
        line
    };
    let of = [
        meta("<system-reminder>Be brief</system-reminder>"),
        meta("<local-command-caveat>Caveat: x</local-command-caveat>"),
        meta("[Image: original 10x10]"),
        user("r", json!("<system-reminder>Be brief</system-reminder>")),
        json!({ "type": "attachment", "uuid": "h", "attachment": { "type": "hook_success", "content": "ok" } }),
        json!({ "type": "file-history-snapshot", "messageId": "x" }),
    ];
    assert_eq!(told(&read(&of)), [""; 0]);
    // They are not even parsed, nor are those that only have such words in them.
    for line in [json!({ "type": "api-request", "system": [{ "role": "system" }] }), json!({ "type": "data-flow-records", "text": "\"type\":\"system\"" }), system("s", "stop_hook_summary", "x")] {
        assert!(!notice::may_be(&line.to_string()), "{line}");
    }
}

#[test]
fn a_summary_is_without_what_only_the_agent_is_reminded_of() {
    let summed = |text: &str| {
        let mut line = user("a", json!(text));
        line["isCompactSummary"] = true.into();
        told(&read(&[line]))
    };
    let reminder = "<system-reminder>\nBe brief.\n</system-reminder>";
    assert_eq!(summed(&format!("It goes on.\n\n{reminder}\nSummary:\n\n{reminder}\n\n1. Cart")), ["Summary a: - | It goes on.\n\nSummary:\n\n1. Cart"]);
    assert_eq!(summed("The tag <system-reminder> is read, </system-reminder> too"), ["Summary a: - | The tag <system-reminder> is read, </system-reminder> too"]);
    assert_eq!(summed("Open:\n<system-reminder>\nno end"), ["Summary a: - | Open:\n<system-reminder>\nno end"]);
    assert_eq!(summed(reminder), [""; 0]);
    // Each is looked at by itself, whatever the one before it is.
    let rest = |before: &str, after: &str| assert_eq!(summed(&format!("{before}{reminder}{after}")), [format!("Summary a: - | {before}1. Cart")]);
    rest("It goes on.\n", "  \r\n \n1. Cart");
    rest("<system-reminder> is a tag.\nMore.\n\n", "\n1. Cart");
    rest("<system-reminder>Brief</system-reminder> is how it looks.\n", "\n1. Cart");
    assert_eq!(summed(&format!("It goes on.\n{reminder}\n\n  - Cart")), ["Summary a: - | It goes on.\n  - Cart"]);
}

#[test]
fn a_long_note_is_cut() {
    let long = "word ".repeat(40_000);
    let mut summary = user("c", json!(long));
    summary["isCompactSummary"] = true.into();
    let all = read(&[thinks("a", &long, None), system("b", "informational", &long), summary]);
    let [Item::Thought { text: Some(thought), .. }, Item::Notice(info), Item::Notice(summary)] = all.items() else { panic!("three notes") };
    for text in [thought, info.text.as_ref().unwrap(), summary.text.as_ref().unwrap()] {
        assert!(text.len() <= limits::TEXT + CUT.len() && text.ends_with(CUT));
    }
    assert_eq!(info.title.as_ref().unwrap().chars().count(), limits::NOTICE_TITLE);
}

/// Who passes over the notes sees what there would be without them.
#[test]
fn the_rest_is_the_same_without_the_notes() {
    let [a, b, c, d] = ["a", "b", "c", "d"].map(reads);
    let of: Vec<Value> = [vec![user("p", json!("Go")), thinks("t1", "", None)], a.to_vec(), vec![thinks("t2", "", None), thinks("t3", "", None)], b.to_vec(), vec![thinks("t4", "", None)], c.to_vec(), vec![system("i", "informational", "Hm")], d.to_vec(), vec![thinks("t5", "", None), json!({ "type": "assistant", "uuid": "m", "message": { "content": [{ "type": "text", "text": "Done" }] } })]].concat();
    let whole = read(&of);
    assert_eq!(told(&whole), ["prompt p: Go", "thought t1: -", "step a: Read 4 files", "thought t2: -", "thought t3: -", "thought t4: -", "Info i: Hm | -", "thought t5: -", "message m: Done"]);
    // In pages from the end, wherever they meet.
    let all = lines(&of);
    for first in 0..all.len() {
        for second in 0..=first {
            let mut paged = Conversation::new(Agent::Claude);
            all[first..].iter().for_each(|line| drop(paged.feed(line)));
            for page in [&all[second..first], &all[..second]] {
                let had: Vec<String> = paged.items().iter().map(|item| item.id().to_string()).collect();
                if let Some(joined) = paged.prepend(page) {
                    assert_eq!(had[joined.at], joined.id);
                    assert!(paged.items().iter().any(|item| item.id() == joined.into) && paged.items().iter().all(|item| item.id() != joined.id));
                }
            }
            assert_eq!(told(&paged), told(&whole), "{second} {first}");
            assert!(paged.items().iter().all(|item| !matches!(item, Item::Step(step) if step.pending || step.note.as_deref() != Some("a.rs, b.rs, c.rs, d.rs"))));
        }
    }
}

#[test]
fn what_codex_thinks_and_how_its_turn_ends_is_told() {
    let item = |item: Value| json!({ "type": "event_msg", "payload": { "type": "item_completed", "turn_id": "t", "started_at_ms": 1_000, "completed_at_ms": 4_500, "item": item } });
    let ends = |kind: &str, turn: &str| json!({ "type": "event_msg", "payload": { "type": kind, "turn_id": turn, "reason": "interrupted", "duration_ms": 75_238 } });
    let fails = |error: Value, turn: &str| {
        let mut line = ends("task_complete", turn);
        line["payload"]["error"] = error;
        line
    };
    let of = [
        item(json!({ "type": "Reasoning", "id": "r1", "summary_text": [], "raw_content": [] })),
        item(json!({ "type": "Reasoning", "id": "r2", "summary_text": ["**Reading the cart**", "It has three lines."], "raw_content": [] })),
        item(json!({ "type": "ContextCompaction", "id": "k" })),
        ends("task_complete", "t1"),
        ends("turn_aborted", "t2"),
        fails(json!({ "message": "The limit is reached.", "codex_error_info": "usage_limit_exceeded" }), "t3"),
        fails(json!({ "codex_error_info": "other" }), "t4"),
        fails(Value::Null, "t5"),
    ];
    assert_eq!(
        told(&read_by(Conversation::new(Agent::Codex), &of)),
        ["thought r1: - | 3s", "thought r2: **Reading the cart**\n\nIt has three lines. | 3s", "Compacted k: Conversation compacted | -", "Worked t1:end: Worked for 1m 15s | -", "Interrupted t2:end: Request interrupted by user | -",
            "Error t3:end: The limit is reached. | -", "Error t4:end: The turn ended with an error | -", "Worked t5:end: Worked for 1m 15s | -"]
    );
}
