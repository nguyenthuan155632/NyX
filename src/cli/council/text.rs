//! An answer as a person reads it. The words of agents are in it, so nothing of them that
//! drives a terminal is printed.

use serde_json::{Map, Value};

/// Its own lines only: what would move the cursor, or hide or turn text around, is left out.
fn plain(text: &str) -> String {
    let drives = |c: char| c.is_control() && !matches!(c, '\n' | '\t') || matches!(c, '\u{200b}'..='\u{200f}' | '\u{202a}'..='\u{202e}' | '\u{2060}'..='\u{2069}' | '\u{feff}');
    text.chars().filter(|c| !drives(*c)).collect()
}

fn word(value: &Value) -> String {
    match value {
        Value::Null => "-".into(),
        Value::String(text) => plain(text),
        Value::Bool(yes) => if *yes { "yes" } else { "no" }.into(),
        other => other.to_string(),
    }
}

fn is_short(value: &Value) -> bool {
    match value {
        Value::String(text) => !text.contains('\n'),
        Value::Array(all) => all.iter().all(|one| matches!(one, Value::String(_) | Value::Number(_)) && is_short(one)) && all.len() <= 12,
        Value::Object(map) => map.is_empty(),
        _ => true,
    }
}

/// Whether there is nothing to say of it.
fn is_empty(value: &Value) -> bool {
    match value {
        Value::Null => true,
        Value::String(text) => text.is_empty(),
        Value::Array(all) => all.is_empty(),
        Value::Object(map) => map.is_empty(),
        _ => false,
    }
}

/// Each field on a line, and what has several below it.
fn fields(map: &Map<String, Value>, deep: usize, out: &mut String) {
    let space = "  ".repeat(deep);
    for (key, value) in map.iter().filter(|(_, value)| !is_empty(value)) {
        let key = plain(key).replace('_', " ");
        if is_short(value) {
            let all = value.as_array().map(|all| all.iter().map(word).collect::<Vec<_>>().join(", "));
            out.push_str(&format!("{space}{key}: {}\n", all.unwrap_or_else(|| word(value))));
        } else {
            out.push_str(&format!("{space}{key}:\n"));
            below(value, deep + 1, out);
        }
    }
}

fn below(value: &Value, deep: usize, out: &mut String) {
    let space = "  ".repeat(deep);
    match value {
        Value::Object(map) => fields(map, deep, out),
        Value::Array(all) => {
            for one in all {
                let mut text = String::new();
                below(one, deep + 1, &mut text);
                // The first line of each begins with a dash.
                let text = text.strip_prefix(&"  ".repeat(deep + 1)).unwrap_or(&text);
                out.push_str(&format!("{space}- {text}"));
            }
        }
        other => word(other).lines().for_each(|line| out.push_str(&format!("{space}{line}\n"))),
    }
}

/// Rows with their columns below each other.
fn table(rows: &Value, columns: &[&str]) -> String {
    let mut all = vec![columns.iter().map(|column| (*column).to_string()).collect::<Vec<_>>()];
    all.extend(rows.as_array().into_iter().flatten().map(|row| columns.iter().map(|column| word(&row[*column]).replace(['\n', '\t'], " ")).collect()));
    let wide = |n: usize| all.iter().map(|row| row[n].chars().count()).max().unwrap_or(0);
    let widths: Vec<usize> = (0..columns.len()).map(wide).collect();
    let line = |row: &Vec<String>| row.iter().zip(&widths).map(|(cell, wide)| format!("{cell:<wide$}")).collect::<Vec<_>>().join("  ").trim_end().to_string();
    all.iter().map(line).collect::<Vec<_>>().join("\n")
}

/// The seats that were offered, and what the person has to do for each.
fn offered(answer: &Value) -> String {
    let mut out = match answer["council"].as_str() {
        Some(id) => format!("The Council {id} began.\n"),
        None => String::new(),
    };
    for seat in answer["seats"].as_array().into_iter().flatten() {
        let who = format!("Seat {}, {}", word(&seat["seat"]), word(&seat["agent"]));
        out.push_str(&match seat["pane"].as_u64() {
            Some(pane) => format!("{who} in pane {pane}. Send it this, if NyX does not wake it:\n  {}\n", word(&seat["sentence"])),
            None => format!("{who}, starts in a new tab with its invitation.\n"),
        });
    }
    out
}

pub fn of(answer: &Value) -> String {
    let Some(map) = answer.as_object() else { return word(answer) };
    if answer["ok"] != true {
        let mut out = word(&answer["say"]);
        if !is_empty(&answer["now"]) {
            out.push_str("\nnow:\n");
            below(&answer["now"], 1, &mut out);
        }
        return out;
    }
    if let Some(text) = answer["text"].as_str() {
        return plain(text);
    }
    if let Some(path) = answer["file"].as_str() {
        return format!("Written to {}", plain(path));
    }
    if answer["panes"].is_array() {
        return if is_empty(&answer["panes"]) { "No agent runs in a pane of NyX.".into() } else { table(&answer["panes"], &["pane", "agent", "title", "folder", "council", "seat"]) };
    }
    if answer["councils"].is_array() {
        return if is_empty(&answer["councils"]) { "There is no Council yet.".into() } else { table(&answer["councils"], &["council", "state", "changed", "title", "folder"]) };
    }
    if answer["seats"].as_array().is_some_and(|seats| seats.iter().any(|seat| seat["sentence"].is_string())) {
        return offered(answer);
    }
    if let Some(all) = answer["help"].as_array() {
        let verbs: Vec<String> = all.iter().map(|verb| format!("  nyx council {}\n      {}", word(&verb["form"]), word(&verb["does"]))).collect();
        return format!("{}\n\n{}\n\nFor the person: nyx council help person", word(&answer["say"]), verbs.join("\n"));
    }
    if let Some(verb) = answer["help"].as_object() {
        return format!("nyx council {}\n  {}", word(&verb["form"]), word(&verb["does"]));
    }
    let shown: Map<String, Value> = map.iter().filter(|(key, _)| *key != "ok").map(|(key, value)| (key.clone(), value.clone())).collect();
    let mut out = String::new();
    fields(&shown, 0, &mut out);
    // An act that says nothing else.
    if out.is_empty() { "done".into() } else { out }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    #[test]
    fn nothing_that_an_agent_wrote_drives_the_terminal() {
        let text = of(&json!({ "ok": true, "thing": { "text": "a\u{1b}[2Jb\u{202e}c\r\nd" }, "left\u{7}": "x" }));
        assert!(!text.chars().any(|c| c.is_control() && c != '\n') && !text.contains('\u{202e}'), "{text:?}");
        assert!(text.contains("a[2Jbc\n"), "{text:?}");
    }

    #[test]
    fn what_has_parts_is_set_in() {
        let text = of(&json!({ "ok": true, "phase": "think", "needs": [{ "kind": "reveal", "id": "s1" }], "plan": null, "ids": ["a", "b"] }));
        assert_eq!(text, "phase: think\nneeds:\n  - kind: reveal\n    id: s1\nids: a, b\n");
    }

    #[test]
    fn a_list_is_a_table_and_a_refusal_its_sentence() {
        let list = of(&json!({ "ok": true, "panes": [{ "pane": 7, "agent": "claude", "title": "x\ny", "folder": "/w" }] }));
        assert_eq!(list, "pane  agent   title  folder  council  seat\n7     claude  x y    /w      -        -");
        assert_eq!(of(&json!({ "ok": false, "error": "held", "say": "Not yet." })), "Not yet.");
        assert_eq!(of(&json!({ "ok": true })), "done");
        let began = of(&json!({ "ok": true, "council": "cn_1", "seats": [{ "seat": "a", "agent": "claude", "pane": 7, "sentence": "NyX Council: join." }, { "seat": "b", "agent": "codex", "new": true, "sentence": "x" }] }));
        assert!(began.contains("pane 7") && began.contains("  NyX Council: join.\n") && began.ends_with("starts in a new tab with its invitation.\n"), "{began}");
    }
}
