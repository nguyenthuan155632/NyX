//! What a Council of NyX needs in Claude Code's `settings.json`, for who asks for it: a
//! second hook at the end of a turn, which waits for news and has the agent go on when
//! there is some, and a rule that lets the agent speak to the Council without a question
//! each time. The hooks that only tell are not touched by it, nor it by them.

use serde_json::{Map, Value, json};

use super::claude::{present, read, strip, written};
use super::Edit;

/// It waits for as long as an agent may rest.
pub const WAKE_TIMEOUT: u64 = 86_400;
/// What Claude Code need not ask about.
pub const COUNCIL_RULE: &str = "Bash(nyx council:*)";

/// The command of the hook that waits, written as [`super::command`].
pub fn wake_command() -> String {
    "sh -c '[ -x \"$NYX_BIN\" ] || exit 0; exec \"$NYX_BIN\" council wake'".into()
}

fn is_wake(hook: &Value) -> bool {
    hook.get("command").and_then(Value::as_str).is_some_and(|command| command.contains("\"$NYX_BIN\" council wake"))
}

fn wanted() -> Value {
    json!({ "type": "command", "command": wake_command(), "asyncRewake": true, "timeout": WAKE_TIMEOUT })
}

/// The rules in `root`. `Err`: they are shaped another way.
fn rules(root: &Map<String, Value>) -> Result<&[Value], String> {
    let Some(permissions) = root.get("permissions") else { return Ok(&[]) };
    let permissions = permissions.as_object().ok_or("`permissions` is not an object")?;
    permissions.get("allow").map_or(Ok(&[]), |allow| allow.as_array().map(Vec::as_slice).ok_or_else(|| "`permissions.allow` is not an array".into()))
}

/// `settings.json` with both in it.
pub fn council_install(text: Option<&str>) -> Edit {
    let refused = |why: String| Edit::Refused(format!("skipped: {why}; add the hook of the Council by hand"));
    let mut root = match read(text) {
        Ok(root) => root,
        Err(why) => return refused(why),
    };
    let ruled = match rules(&root) {
        Ok(rules) => rules.iter().any(|rule| rule == COUNCIL_RULE),
        Err(why) => return refused(why),
    };
    let hooked = matches!(present(&root, is_wake)[..], [("Stop", hook)] if *hook == wanted());
    if ruled && hooked {
        return Edit::Unchanged;
    }
    let mut what = Vec::new();
    if !hooked {
        what.push(if strip(&mut root, is_wake) > 0 { "replace the hook of the Council" } else { "add the hook of the Council" });
        let stops = root.entry("hooks").or_insert_with(|| json!({})).as_object_mut().map(|hooks| hooks.entry("Stop").or_insert_with(|| json!([])));
        if let Some(groups) = stops.and_then(Value::as_array_mut) {
            groups.push(json!({ "hooks": [wanted()] }));
        }
    }
    if !ruled {
        what.push("allow `nyx council`");
        let allow = root.entry("permissions").or_insert_with(|| json!({})).as_object_mut().map(|permissions| permissions.entry("allow").or_insert_with(|| json!([])));
        if let Some(rules) = allow.and_then(Value::as_array_mut) {
            rules.push(COUNCIL_RULE.into());
        }
    }
    Edit::Changed(written(root), what.join(", "))
}

/// `settings.json` without them. Everything else stays.
pub fn council_remove(text: Option<&str>) -> Edit {
    let refused = |why: String| Edit::Refused(format!("skipped: {why}; remove the hook of the Council by hand"));
    let mut root = match read(text) {
        Ok(root) => root,
        Err(why) => return refused(why),
    };
    if let Err(why) = rules(&root) {
        return refused(why);
    }
    let mut gone = strip(&mut root, is_wake);
    if let Some(Value::Object(permissions)) = root.get_mut("permissions")
        && let Some(Value::Array(rules)) = permissions.get_mut("allow")
    {
        let before = rules.len();
        rules.retain(|rule| rule != COUNCIL_RULE);
        gone += before - rules.len();
        if before > rules.len() && rules.is_empty() {
            permissions.shift_remove("allow");
            if permissions.is_empty() {
                root.shift_remove("permissions");
            }
        }
    }
    if gone == 0 { Edit::Unchanged } else { Edit::Changed(written(root), "remove what the Council needs".into()) }
}

#[cfg(test)]
mod tests {
    use super::super::{claude_install, claude_remove};
    use super::*;

    const SETTINGS: &str = include_str!("../../tests/fixtures/setup/settings.json");

    fn changed(edit: Edit) -> String {
        match edit {
            Edit::Changed(text, _) => text,
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn it_is_added_once_beside_the_hooks_that_tell_and_taken_away_alone() {
        let told = changed(claude_install(Some(SETTINGS)));
        let both = changed(council_install(Some(&told)));
        let root: Value = serde_json::from_str(&both).unwrap();
        let last = root["hooks"]["Stop"].as_array().unwrap().last().unwrap();
        assert_eq!(*last, json!({ "hooks": [{ "type": "command", "command": r#"sh -c '[ -x "$NYX_BIN" ] || exit 0; exec "$NYX_BIN" council wake'"#, "asyncRewake": true, "timeout": 86400 }] }));
        assert!(root["permissions"]["allow"].as_array().unwrap().iter().any(|rule| rule == COUNCIL_RULE));
        assert_eq!(council_install(Some(&both)), Edit::Unchanged);
        assert_eq!(claude_install(Some(&both)), Edit::Unchanged, "who sets the others up again keeps it");
        assert_eq!(changed(council_remove(Some(&both))), told);
        let alone = changed(claude_remove(Some(&both)));
        assert_eq!(council_install(Some(&alone)), Edit::Unchanged);
        assert_eq!(council_remove(Some(&told)), Edit::Unchanged);
    }

    #[test]
    fn a_file_that_has_nothing_of_it_is_as_it_was_after() {
        let text = changed(council_install(None));
        assert_eq!(changed(council_remove(Some(&text))), "{}\n");
        let own = "{\n  \"permissions\": {\n    \"allow\": [],\n    \"deny\": [\n      \"Bash(rm:*)\"\n    ]\n  }\n}\n";
        let with = changed(council_install(Some(own)));
        assert!(changed(council_remove(Some(&with))).contains("Bash(rm:*)"));
    }

    #[test]
    fn another_version_is_replaced_and_what_is_odd_is_left() {
        let old = json!({ "hooks": { "Stop": [{ "hooks": [{ "type": "command", "command": "\"$NYX_BIN\" council wake", "timeout": 60 }] }] } }).to_string();
        let new = changed(council_install(Some(&old)));
        assert_eq!(new.matches("council wake").count(), 1);
        for odd in ["[]", "{\"permissions\":[]}", "{\"permissions\":{\"allow\":1}}", "{\"hooks\":{\"Stop\":1}}", "nonsense"] {
            assert!(matches!(council_install(Some(odd)), Edit::Refused(_)) && matches!(council_remove(Some(odd)), Edit::Refused(_)), "{odd}");
        }
    }
}
