use serde_json::{Value, json};

use super::*;

const SETTINGS: &str = include_str!("../../tests/fixtures/setup/settings.json");
const CONFIG: &str = include_str!("../../tests/fixtures/setup/config.toml");

fn changed(edit: Edit) -> (String, String) {
    match edit {
        Edit::Changed(text, what) => (text, what),
        other => panic!("not changed: {other:?}"),
    }
}

#[test]
fn the_command_does_nothing_outside_nyx() {
    assert_eq!(command(Agent::Claude, "Stop"), r#"sh -c '[ -x "$NYX_BIN" ] || exit 0; exec "$NYX_BIN" agent claude Stop'"#);
    assert!(is_ours(Agent::Claude, &command(Agent::Claude, "Stop")) && !is_ours(Agent::Codex, &command(Agent::Claude, "Stop")));
    assert!(is_ours(Agent::Codex, r#""$NYX_BIN" agent codex Stop"#), "one of another version");
    assert!(!is_ours(Agent::Claude, "~/.claude/hooks/notify.sh agent claude"));
}

/// The command runs as written: with no NyX there it ends well and silent, and
/// with one it runs it with what the agent wrote.
#[cfg(unix)]
#[test]
fn the_command_runs_in_a_shell() {
    use std::io::Write;
    use std::process::{Command, Stdio};
    let run = |bin: Option<&str>| {
        let mut shell = Command::new("sh");
        shell.args(["-c", &command(Agent::Claude, "Stop")]).stdin(Stdio::piped()).stdout(Stdio::piped()).stderr(Stdio::piped());
        match bin {
            Some(bin) => shell.env("NYX_BIN", bin),
            None => shell.env_remove("NYX_BIN"),
        };
        let mut child = shell.spawn().unwrap();
        child.stdin.take().unwrap().write_all(b"{\"a\":1}").unwrap();
        let out = child.wait_with_output().unwrap();
        (out.status.code(), String::from_utf8_lossy(&out.stdout).into_owned(), out.stderr.is_empty())
    };
    assert_eq!(run(None), (Some(0), String::new(), true));
    assert_eq!(run(Some("/no/such/nyx")), (Some(0), String::new(), true));
    // `echo` in the place of NyX says what it was told.
    assert_eq!(run(Some("/bin/echo")), (Some(0), "agent claude Stop\n".into(), true));
}

#[test]
fn claude_hooks_are_added_once_and_keep_the_rest() {
    let (text, what) = changed(claude_install(Some(SETTINGS)));
    assert_eq!(what, "add the agent hooks");
    assert_eq!(claude_install(Some(&text)), Edit::Unchanged);
    let (before, after): (Value, Value) = (serde_json::from_str(SETTINGS).unwrap(), serde_json::from_str(&text).unwrap());
    let keys = |value: &Value| value.as_object().unwrap().keys().cloned().collect::<Vec<_>>();
    assert_eq!(keys(&after), keys(&before), "the keys keep their order");
    for key in ["model", "env", "permissions", "statusLine"] {
        assert_eq!(after[key], before[key]);
    }
    // The hooks that were there are the first of their events, as they were.
    assert_eq!(after["hooks"]["PreToolUse"][0], before["hooks"]["PreToolUse"][0]);
    assert_eq!(after["hooks"]["SessionEnd"][0], before["hooks"]["SessionEnd"][0]);
    assert_eq!(keys(&after["hooks"])[..2], ["PreToolUse", "SessionEnd"]);
    for event in CLAUDE_EVENTS {
        let timeout = if event == "PermissionRequest" { 3600 } else { 5 };
        let group = after["hooks"][event].as_array().unwrap().last().unwrap();
        assert_eq!(group, &json!({ "hooks": [{ "type": "command", "command": command(Agent::Claude, event), "timeout": timeout }] }), "{event}");
    }
    assert!(text.ends_with("}\n") && text.contains("\n  \"hooks\": {\n    \"PreToolUse\": [\n"));

    let (removed, what) = changed(claude_remove(Some(&text)));
    assert_eq!(what, "remove the agent hooks");
    assert_eq!(serde_json::from_str::<Value>(&removed).unwrap(), before);
    assert_eq!(claude_remove(Some(&removed)), Edit::Unchanged);
}

#[test]
fn claude_hooks_in_a_file_that_is_not_there() {
    for none in [None, Some(""), Some("  \n")] {
        let (text, _) = changed(claude_install(none));
        let root: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(root.as_object().unwrap().keys().collect::<Vec<_>>(), ["hooks"]);
        assert_eq!(root["hooks"].as_object().unwrap().keys().collect::<Vec<_>>(), CLAUDE_EVENTS);
        assert_eq!(changed(claude_remove(Some(&text))).0, "{}\n");
        assert_eq!(claude_remove(none), Edit::Unchanged);
    }
}

#[test]
fn claude_hooks_of_another_version_are_replaced() {
    let old = json!({ "hooks": {
        "Stop": [{ "hooks": [{ "type": "command", "command": "say done" }, { "type": "command", "command": "\"$NYX_BIN\" agent claude Stop" }] }],
        "PreCompact": [{ "matcher": "", "hooks": [{ "type": "command", "command": "\"$NYX_BIN\" agent claude PreCompact" }] }],
    } });
    let (text, what) = changed(claude_install(Some(&old.to_string())));
    assert_eq!(what, "replace the agent hooks");
    let new: Value = serde_json::from_str(&text).unwrap();
    assert_eq!(new["hooks"]["Stop"], json!([{ "hooks": [{ "type": "command", "command": "say done" }] }, { "hooks": [{ "type": "command", "command": command(Agent::Claude, "Stop"), "timeout": 5 }] }]));
    assert_eq!(new["hooks"].get("PreCompact"), None, "an event NyX hears no more of");
    assert_eq!(claude_install(Some(&text)), Edit::Unchanged);
    // One of them taken out by hand: all are written again, once.
    let mut less = new.clone();
    less["hooks"].as_object_mut().unwrap().shift_remove("Interrupt");
    let (again, _) = changed(claude_install(Some(&less.to_string())));
    assert_eq!(serde_json::from_str::<Value>(&again).unwrap()["hooks"]["Stop"], new["hooks"]["Stop"]);
    assert_eq!(again.matches("agent claude ").count(), CLAUDE_EVENTS.len());
}

/// NyX heard nothing of subagents before.
#[test]
fn hooks_from_before_there_were_subagents_get_those_two_and_none_twice() {
    let mut old: Value = serde_json::from_str(&changed(claude_install(None)).0).unwrap();
    let hooks = old["hooks"].as_object_mut().unwrap();
    hooks.shift_remove("SubagentStart").unwrap();
    // One of the person's own for the same event stays.
    hooks.insert("SubagentStop".into(), json!([{ "hooks": [{ "type": "command", "command": "say sub" }] }]));
    let (text, _) = changed(claude_install(Some(&old.to_string())));
    for event in CLAUDE_EVENTS {
        assert_eq!(text.matches(&format!("agent claude {event}'")).count(), 1, "{event}");
    }
    assert_eq!((text.matches("agent claude ").count(), text.matches("say sub").count()), (CLAUDE_EVENTS.len(), 1));
    assert_eq!(claude_install(Some(&text)), Edit::Unchanged);
}

#[test]
fn settings_that_are_not_understood_are_left() {
    for odd in ["{", "[]", "7", r#"{"hooks":[]}"#, r#"{"hooks":{"Stop":{}}}"#, "{ // a comment\n}"] {
        assert!(matches!(claude_install(Some(odd)), Edit::Refused(why) if why.starts_with("skipped: ") && why.ends_with("; add the hooks by hand")), "{odd}");
        assert!(matches!(claude_remove(Some(odd)), Edit::Refused(_)), "{odd}");
    }
    // Groups written another way are not looked into, and stay.
    let odd = r#"{"hooks":{"Stop":[7,{"hooks":"x"},{}]}}"#;
    let (text, _) = changed(claude_install(Some(odd)));
    assert_eq!(serde_json::from_str::<Value>(&text).unwrap()["hooks"]["Stop"].as_array().unwrap()[..3], [json!(7), json!({ "hooks": "x" }), json!({})]);
    assert_eq!(serde_json::from_str::<Value>(&changed(claude_remove(Some(&text))).0).unwrap(), serde_json::from_str::<Value>(odd).unwrap());
}

#[test]
fn codex_hooks_are_a_block_at_the_end_of_the_file() {
    let (text, what) = changed(codex_install(Some(CONFIG)));
    assert_eq!(what, "add the agent hooks");
    assert!(text.starts_with(CONFIG), "what was there stays, byte for byte");
    let added = &text[CONFIG.len()..];
    assert!(added.starts_with(&format!("\n{CODEX_BEGIN}\n")) && added.ends_with(&format!("{CODEX_END}\n")));
    for event in CODEX_EVENTS {
        let entry = format!("[[hooks.{event}]]\n[[hooks.{event}.hooks]]\ntype = \"command\"\ncommand = \"sh -c '[ -x \\\"$NYX_BIN\\\" ] || exit 0; exec \\\"$NYX_BIN\\\" agent codex {event}'\"\n");
        assert_eq!(added.matches(&entry).count(), 1, "{event}");
    }
    assert_eq!(codex_install(Some(&text)), Edit::Unchanged);
    assert_eq!(changed(codex_remove(Some(&text))), (CONFIG.to_string(), "remove the agent hooks".to_string()));
    assert_eq!(codex_remove(Some(CONFIG)), Edit::Unchanged);
}

#[test]
fn codex_hooks_in_a_file_that_is_not_there_or_ends_oddly() {
    let (alone, _) = changed(codex_install(None));
    assert!(alone.starts_with(CODEX_BEGIN) && alone.ends_with(&format!("{CODEX_END}\n")));
    assert_eq!(changed(codex_install(Some("\n"))).0, alone);
    assert_eq!(changed(codex_remove(Some(&alone))).0, "");
    assert_eq!(codex_remove(None), Edit::Unchanged);
    // One empty line is before the block, and is gone with it.
    for before in ["model = \"x\"", "model = \"x\"\n", "model = \"x\"\n\n"] {
        let (text, _) = changed(codex_install(Some(before)));
        assert!(text.starts_with(before) && text.contains(&format!("\"\n\n{CODEX_BEGIN}\n")), "{before:?}");
        assert_eq!(codex_install(Some(&text)), Edit::Unchanged);
        assert_eq!(changed(codex_remove(Some(&text))).0, "model = \"x\"\n", "{before:?}");
    }
}

#[test]
fn a_codex_block_of_another_version_is_replaced_where_it_is() {
    let old = format!("model = \"x\"\n\n{CODEX_BEGIN}\n[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = \"command\"\ncommand = \"old\"\n{CODEX_END}\n\n[profiles.fast]\nmodel = \"y\"\n");
    let (text, what) = changed(codex_install(Some(&old)));
    assert_eq!(what, "replace the agent hooks");
    assert!(text.starts_with(&format!("model = \"x\"\n\n{CODEX_BEGIN}\n")) && text.ends_with(&format!("{CODEX_END}\n\n[profiles.fast]\nmodel = \"y\"\n")) && !text.contains("\"old\""));
    assert_eq!(codex_install(Some(&text)), Edit::Unchanged);
    assert_eq!(changed(codex_remove(Some(&text))).0, "model = \"x\"\n\n[profiles.fast]\nmodel = \"y\"\n");
}

#[test]
fn a_config_whose_hooks_are_values_is_left() {
    for odd in ["hooks = {}\n", "hooks.Stop = []\n", "[hooks]\nStop = [{ hooks = [] }]\n", "[hooks]\n\"Stop\" = []\n", " hooks = { Stop = [] }"] {
        assert!(matches!(codex_install(Some(odd)), Edit::Refused(why) if why.starts_with("skipped: `hooks") && why.ends_with("add the hooks by hand")), "{odd}");
    }
    // What only looks like it is not in the way.
    for fine in ["[features]\nhooks = true\n", "[hooks.state]\nStop = \"sha\"\n", "# hooks = {}\n", "[hooks]\nother = 1\n", "[[hooks.Stop]]\n[[hooks.Stop.hooks]]\ntype = \"command\"\ncommand = \"say done\"\n", "[mcp_servers.hooks]\nStop = 1\n"] {
        assert!(matches!(codex_install(Some(fine)), Edit::Changed(..)), "{fine}");
    }
    // Marks that are no pair: nothing is guessed.
    for odd in [format!("{CODEX_BEGIN}\n"), format!("{CODEX_END}\n{CODEX_BEGIN}\n"), format!("{CODEX_BEGIN}\n{CODEX_END}\n{CODEX_BEGIN}\n{CODEX_END}\n")] {
        assert!(matches!(codex_install(Some(&odd)), Edit::Refused(_)) && matches!(codex_remove(Some(&odd)), Edit::Refused(_)), "{odd}");
    }
}

#[test]
fn what_codex_writes_into_the_block_is_kept() {
    let trust = "[hooks.state]\n\n[hooks.state.\"/c/config.toml:stop:0:0\"]\ntrusted_hash = \"sha256:0f3a\"\n";
    let (text, _) = changed(codex_install(Some("model = \"x\"\n")));
    let written = text.replace(CODEX_END, &format!("\n{trust}{CODEX_END}"));
    assert_ne!(written, text);
    assert_eq!(changed(codex_remove(Some(&written))).0, format!("model = \"x\"\n\n{trust}"));
    let (new, _) = changed(codex_install(Some(&written)));
    assert_eq!(new, format!("model = \"x\"\n\n{trust}\n{}", &text["model = \"x\"\n\n".len()..]));
    assert_eq!(codex_install(Some(&new)), Edit::Unchanged);
}
