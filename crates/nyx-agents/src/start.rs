//! The command that starts an agent with the settings of another one.
//!
//! Only what is known is in it: what is left out is as the program has it by
//! itself. It is a new session, so nothing of the other conversation is named.

use crate::hook::Agent;
use crate::info::Info;

/// The levels that `claude --effort` takes. With another word it warns and goes on.
pub(crate) const EFFORTS: [&str; 5] = ["low", "medium", "high", "xhigh", "max"];

/// What `claude --permission-mode` takes, by the words of [`Info::mode`]. It ends at
/// once with any other. `default` is what its help calls `manual`: older versions know
/// only the one.
pub(crate) const MODES: [(&str, &str); 6] = [
    ("default", "default"),
    ("accept edits", "acceptEdits"),
    ("plan", "plan"),
    ("auto", "auto"),
    ("don't ask", "dontAsk"),
    // The same as `--dangerously-skip-permissions`.
    ("bypass permissions", "bypassPermissions"),
];

/// The efforts of the models of Codex 0.180.0. It takes any word and says nothing.
const CODEX_EFFORTS: [&str; 7] = ["low", "medium", "high", "xhigh", "max", "ultra", "persistent"];

/// The line for a shell that starts `agent` as one that runs with `info`. The folder is
/// not in it: the shell has to be there.
pub fn like(agent: Agent, info: &Info) -> String {
    let mut settings: Vec<String> = Vec::new();
    let mut words = vec![agent.program()];
    let model = info.model_id.as_deref();
    match agent {
        Agent::Claude => {
            let mode = MODES.iter().find(|(said, _)| info.mode.as_deref() == Some(said)).map(|(_, mode)| *mode);
            let effort = info.effort.as_deref().filter(|effort| EFFORTS.contains(effort));
            for (flag, value) in [("--model", model), ("--permission-mode", mode), ("--effort", effort)] {
                words.extend(value.into_iter().flat_map(|value| [flag, value]));
            }
        }
        Agent::Codex => {
            words.extend(model.into_iter().flat_map(|model| ["-m", model]));
            let rights = info.rights.unwrap_or_default();
            if (rights.approval, rights.sandbox) == (Some("never"), Some("danger-full-access")) {
                words.push("--dangerously-bypass-approvals-and-sandbox");
            } else {
                // Everything can be reached only where it is known when it asks.
                let sandbox = rights.sandbox.filter(|sandbox| rights.approval.is_some() || *sandbox != "danger-full-access");
                for (flag, value) in [("-a", rights.approval), ("-s", sandbox)] {
                    words.extend(value.into_iter().flat_map(|value| [flag, value]));
                }
            }
            // These two have no option of their own. Who is asked has to be said: with
            // `-a on-request -s workspace-write` alone it is not the person.
            let reviewer = rights.reviewer.filter(|_| rights.approval == Some("on-request"));
            let effort = info.effort.as_deref().filter(|effort| CODEX_EFFORTS.contains(effort));
            settings.extend(reviewer.map(|who| format!("approvals_reviewer={who}")));
            settings.extend(effort.map(|effort| format!("model_reasoning_effort={effort}")));
            words.extend(settings.iter().flat_map(|setting| ["-c", setting.as_str()]));
        }
    }
    words.into_iter().map(quoted).collect::<Vec<_>>().join(" ")
}

/// `word` as every shell reads it back. `[1m]` at the end of a model would be a pattern.
fn quoted(word: &str) -> String {
    let plain = |b: u8| b.is_ascii_alphanumeric() || b"-_./:@=".contains(&b);
    if !word.is_empty() && word.bytes().all(plain) { word.into() } else { format!("'{}'", word.replace('\'', r"'\''")) }
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::hook;
    use crate::transcript::{Conversation, Line};

    fn claude(hook: serde_json::Value) -> String {
        let mut input = json!({ "hook_event_name": "PreToolUse", "session_id": "s", "tool_name": "Bash", "tool_input": {} });
        input.as_object_mut().unwrap().extend(hook.as_object().cloned().unwrap());
        like(Agent::Claude, &hook::of_value(Agent::Claude, &input).unwrap().info)
    }

    #[test]
    fn claude_starts_with_all_that_is_known() {
        let line = claude(json!({ "model": "claude-fable-5-2", "permission_mode": "bypassPermissions", "effort": { "level": "xhigh" } }));
        assert_eq!(line, "claude --model claude-fable-5-2 --permission-mode bypassPermissions --effort xhigh");
        let line = claude(json!({ "model": "claude-opus-5-6[1m]", "permission_mode": "plan", "effort": { "level": "low" } }));
        assert_eq!(line, "claude --model 'claude-opus-5-6[1m]' --permission-mode plan --effort low");
    }

    #[test]
    fn every_mode_and_every_effort_is_said_as_claude_takes_it() {
        for mode in ["default", "acceptEdits", "plan", "auto", "dontAsk", "bypassPermissions"] {
            assert_eq!(claude(json!({ "permission_mode": mode })), format!("claude --permission-mode {mode}"));
        }
        for effort in EFFORTS {
            assert_eq!(claude(json!({ "effort": { "level": effort } })), format!("claude --effort {effort}"));
        }
    }

    #[test]
    fn what_is_not_known_is_left_out() {
        assert_eq!(claude(json!({})), "claude");
        assert_eq!(claude(json!({ "permission_mode": "yolo", "effort": { "level": "ludicrous" }, "model": "<synthetic>" })), "claude");
        assert_eq!(claude(json!({ "model": "claude-sonnet-5-6", "permission_mode": "later" })), "claude --model claude-sonnet-5-6");
        // A status line has only the name, which is no id.
        assert_eq!(like(Agent::Claude, &Info::of_status_line("Fable 5.2 · ctx 14%")), "claude");
        for no_id in ["--resume", "a b", "x; rm -rf ~", "$(id)", "a'b", "a\nb"] {
            assert_eq!(claude(json!({ "model": no_id })), "claude", "{no_id}");
        }
    }

    fn codex(turn: serde_json::Value) -> String {
        let mut all = Conversation::new(Agent::Codex);
        all.feed(&Line { offset: 0, text: json!({ "type": "turn_context", "payload": turn }).to_string() });
        like(Agent::Codex, all.info())
    }

    #[test]
    fn codex_starts_with_all_that_is_known() {
        let turn = |approval: &str, reviewer: &str, sandbox: &str, effort: &str| {
            codex(json!({ "model": "gpt-6.2-sol", "approval_policy": approval, "approvals_reviewer": reviewer, "sandbox_policy": { "type": sandbox }, "effort": effort }))
        };
        for sandbox in ["read-only", "workspace-write", "danger-full-access"] {
            for who in ["user", "auto_review"] {
                let line = turn("on-request", who, sandbox, "high");
                assert_eq!(line, format!("codex -m gpt-6.2-sol -a on-request -s {sandbox} -c approvals_reviewer={who} -c model_reasoning_effort=high"));
            }
        }
        // Nobody is asked, so it does not say who.
        for sandbox in ["read-only", "workspace-write"] {
            assert_eq!(turn("never", "user", sandbox, "low"), format!("codex -m gpt-6.2-sol -a never -s {sandbox} -c model_reasoning_effort=low"));
        }
        assert_eq!(turn("never", "user", "danger-full-access", "max"), "codex -m gpt-6.2-sol --dangerously-bypass-approvals-and-sandbox -c model_reasoning_effort=max");
        for effort in CODEX_EFFORTS {
            assert_eq!(codex(json!({ "effort": effort })), format!("codex -c model_reasoning_effort={effort}"));
        }
    }

    #[test]
    fn what_codex_does_not_take_is_left_out_one_by_one() {
        assert_eq!(codex(json!({})), "codex");
        let sandbox = |kind: &str| json!({ "type": kind });
        assert_eq!(codex(json!({ "approval_policy": "untrusted", "approvals_reviewer": "user", "sandbox_policy": sandbox("read-only") })), "codex -s read-only");
        assert_eq!(codex(json!({ "approval_policy": { "granular": {} }, "sandbox_policy": sandbox("danger-full-access") })), "codex");
        assert_eq!(codex(json!({ "approval_policy": "never", "sandbox_policy": sandbox("external-sandbox") })), "codex -a never");
        assert_eq!(codex(json!({ "approval_policy": "on-request", "approvals_reviewer": "$(id)" })), "codex -a on-request");
        assert_eq!(codex(json!({ "model": "a b", "effort": "ludicrous", "approval_policy": "never" })), "codex -a never");
    }

    #[test]
    fn the_hooks_of_codex_say_only_its_model() {
        let info = |input: &str| hook::parse(Agent::Codex, input).unwrap().info;
        let all = info(r#"{"hook_event_name":"Stop","model":"gpt-6.2-sol","permission_mode":"default"}"#);
        assert_eq!(like(Agent::Codex, &all), "codex -m gpt-6.2-sol");
        assert_eq!(like(Agent::Codex, &info(r#"{"hook_event_name":"Stop"}"#)), "codex");
    }

    #[test]
    fn a_word_comes_back_from_the_shell_as_it_was() {
        for word in ["plain-1.2:0/a@b", "", "with space", "it's", "a[1m]", "$HOME `id` \"x\" \\ *", "''"] {
            let out = std::process::Command::new("/bin/sh").arg("-c").arg(format!("printf %s {}", quoted(word))).output().unwrap();
            assert_eq!(String::from_utf8(out.stdout).unwrap(), word);
        }
    }
}
