//! What can be chosen for an agent that is to be started, in the words in which
//! [`Info`] says what one runs with, and back from those words to the settings.

use crate::hook::Agent;
use crate::info::{self, Info, Rights};
use crate::start::{EFFORTS, MODES};

/// What Codex may do unasked, by what its transcript makes of it.
const CODEX_MODES: [(&str, Rights); 7] = [
    ("on-request, read-only", rights("on-request", Some("user"), "read-only")),
    ("on-request, workspace-write", rights("on-request", Some("user"), "workspace-write")),
    ("on-request, danger-full-access", rights("on-request", Some("user"), "danger-full-access")),
    ("auto-review, workspace-write", rights("on-request", Some("auto_review"), "workspace-write")),
    ("never, read-only", rights("never", None, "read-only")),
    ("never, workspace-write", rights("never", None, "workspace-write")),
    ("bypass permissions", rights("never", None, "danger-full-access")),
];

/// What Claude Code takes for the newest model of a kind, and what each is called. Its help
/// and its documents name them. Not here: `best`, which is `opus`, `default`, which is
/// choosing nothing, and the forms with `[1m]`, which change nothing any more.
const ALIASES: [(&str, &str); 5] = [("opus", "Opus (latest)"), ("sonnet", "Sonnet (latest)"), ("haiku", "Haiku (latest)"), ("fable", "Fable (latest)"), ("opusplan", "Opus to plan, Sonnet to work")];

const fn rights(approval: &'static str, reviewer: Option<&'static str>, sandbox: &'static str) -> Rights {
    Rights { approval: Some(approval), reviewer, sandbox: Some(sandbox) }
}

/// How hard it can think: what both programs take.
pub fn efforts() -> &'static [&'static str] {
    &EFFORTS
}

/// What it can be allowed to do unasked.
pub fn modes(agent: Agent) -> Vec<&'static str> {
    match agent {
        Agent::Claude => MODES.iter().map(|(said, _)| *said).collect(),
        Agent::Codex => CODEX_MODES.iter().map(|(said, _)| *said).collect(),
    }
}

/// The models that it takes whatever it ran with before. Codex says its own in its files.
pub fn models(agent: Agent) -> Vec<&'static str> {
    match agent {
        Agent::Claude => ALIASES.iter().map(|(id, _)| *id).collect(),
        Agent::Codex => Vec::new(),
    }
}

/// Whether `id` can be one of a model: it ends up in a command.
pub fn is_model(id: &str) -> bool {
    info::model_id(id).is_some()
}

/// How the model `id` is called where it is chosen. One with a longer context has the
/// name of the other, so that is said as well.
pub fn model_name(id: &str) -> String {
    if let Some((_, name)) = ALIASES.iter().find(|(alias, _)| *alias == id) {
        return (*name).into();
    }
    let name = info::model(id).unwrap_or_else(|| id.into());
    if id.ends_with("[1m]") { format!("{name} (1M context)") } else { name }
}

/// The settings that these words are, for [`start::like`](crate::start::like). `None` when
/// one of them is not among those above, or is no id of a model.
pub fn chosen(agent: Agent, model: Option<&str>, effort: Option<&str>, mode: Option<&str>) -> Option<Info> {
    let fits = model.is_none_or(is_model) && effort.is_none_or(|effort| EFFORTS.contains(&effort)) && mode.is_none_or(|mode| modes(agent).contains(&mode));
    fits.then(|| Info {
        model_id: model.map(Into::into),
        effort: effort.map(Into::into),
        mode: mode.map(Into::into),
        rights: CODEX_MODES.iter().find(|(said, _)| agent == Agent::Codex && mode == Some(said)).map(|(_, rights)| *rights),
        ..Info::default()
    })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;
    use crate::start::like;
    use crate::transcript::{Conversation, Line};

    fn line(agent: Agent, model: Option<&str>, effort: Option<&str>, mode: Option<&str>) -> String {
        like(agent, &chosen(agent, model, effort, mode).unwrap())
    }

    #[test]
    fn what_is_chosen_is_in_the_command_and_the_rest_is_not() {
        assert_eq!(line(Agent::Claude, None, None, None), "claude");
        assert_eq!(line(Agent::Claude, Some("claude-opus-5-6[1m]"), Some("max"), Some("don't ask")), "claude --model 'claude-opus-5-6[1m]' --permission-mode dontAsk --effort max");
        assert_eq!(line(Agent::Codex, None, Some("low"), None), "codex -c model_reasoning_effort=low");
        assert_eq!(line(Agent::Codex, Some("gpt-6.2-sol"), None, Some("on-request, read-only")), "codex -m gpt-6.2-sol -a on-request -s read-only -c approvals_reviewer=user");
        assert_eq!(line(Agent::Codex, None, None, Some("bypass permissions")), "codex --dangerously-bypass-approvals-and-sandbox");
        for agent in [Agent::Claude, Agent::Codex] {
            let of = |mode: &&str| line(agent, None, None, Some(mode));
            assert!(modes(agent).iter().all(|mode| of(mode) != agent.program()), "every mode says something");
        }
    }

    #[test]
    fn what_is_not_offered_is_not_taken() {
        for agent in [Agent::Claude, Agent::Codex] {
            assert_eq!(chosen(agent, None, Some("ludicrous"), None), None);
            assert_eq!(chosen(agent, None, None, Some("yolo")), None);
            for no_id in ["--resume", "a b", "x; rm -rf ~", "$(id)", ""] {
                assert_eq!(chosen(agent, Some(no_id), None, None), None, "{no_id}");
            }
        }
        assert_eq!(chosen(Agent::Claude, None, None, Some("never, read-only")), None);
        assert_eq!(chosen(Agent::Codex, None, None, Some("plan")), None);
    }

    /// An agent that was started so says the same words of itself.
    #[test]
    fn the_modes_of_codex_are_called_as_its_transcript_has_them() {
        for (said, rights) in CODEX_MODES {
            let turn = json!({ "approval_policy": rights.approval, "approvals_reviewer": rights.reviewer.unwrap_or("user"), "sandbox_policy": { "type": rights.sandbox } });
            let mut all = Conversation::new(Agent::Codex);
            all.feed(&Line { offset: 0, text: json!({ "type": "turn_context", "payload": turn }).to_string() });
            assert_eq!(all.info().mode.as_deref(), Some(said));
        }
    }

    #[test]
    fn the_newest_of_a_kind_can_always_be_had() {
        assert_eq!(models(Agent::Claude), ["opus", "sonnet", "haiku", "fable", "opusplan"]);
        assert!(models(Agent::Codex).is_empty());
        for alias in models(Agent::Claude) {
            assert_eq!(line(Agent::Claude, Some(alias), None, None), format!("claude --model {alias}"));
            assert_ne!(model_name(alias), alias);
        }
    }

    #[test]
    fn a_model_with_a_longer_context_is_told_apart() {
        assert_eq!((model_name("claude-opus-5-6"), model_name("claude-opus-5-6[1m]"), model_name("gpt-6.2-sol")), ("Opus 5.6".into(), "Opus 5.6 (1M context)".into(), "gpt-6.2-sol".into()));
    }
}
