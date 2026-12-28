//! What an agent runs with: its model, how hard it thinks, how full its context
//! is, what it cost, and what it may do unasked.
//!
//! The hooks say the most, the transcript says it again for an agent without
//! hooks, and only the status line that `nyx setup` installs knows how full the
//! context of Claude Code is and what it cost. What nobody says is not guessed.

use std::path::PathBuf;

use serde_json::{Map, Value};

use crate::text::one_line;

/// Longest word that is kept, in characters.
const WORD: usize = 60;
/// Longest id of a model. One in the cloud of somebody else is a path.
const ID: usize = 200;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Info {
    /// As a person calls it: "Opus 5.6".
    pub model: Option<String>,
    /// The id of that model, as the agent takes it: "claude-opus-5-6[1m]". `None` when
    /// only its name was said.
    pub model_id: Option<String>,
    /// As the agent calls it: "high".
    pub effort: Option<String>,
    pub context_pct: Option<u8>,
    /// What the session cost, as "$0.32".
    pub cost: Option<String>,
    /// What it may do unasked: "default", "plan", "bypass permissions".
    pub mode: Option<String>,
    /// What `mode` says of Codex, as its command line takes it. Only the transcript has it,
    /// in lines that say all the settings at once.
    pub rights: Option<Rights>,
    pub cwd: Option<PathBuf>,
}

/// What Codex may do unasked, in words that its options take. `None` is one that is not
/// known, or that no option can say.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rights {
    /// When it asks: `on-request` or `never`.
    pub approval: Option<&'static str>,
    /// Who is asked: `user` or `auto_review`.
    pub reviewer: Option<&'static str>,
    /// What its commands can reach: `read-only`, `workspace-write` or `danger-full-access`.
    pub sandbox: Option<&'static str>,
}

impl Info {
    /// This, and `older` where this says nothing.
    ///
    /// Where only `older` has the rights of Codex, its settings are of the transcript, and
    /// this is of the hooks: those say "default" for most of what it may do, and nothing when a
    /// setting is changed.
    pub fn over(mut self, mut older: Info) -> Info {
        if self.rights.is_some() {
            // It says all of them, so what it leaves out is not as it was.
            (older.effort, older.mode) = (None, None);
        } else if older.rights.is_some() {
            self.mode = older.mode.take().or(self.mode);
            self.effort = older.effort.take().or(self.effort);
            if older.model_id.is_some() {
                (self.model, self.model_id) = (older.model.take(), older.model_id.take());
            }
        }
        let model = self.model.or(older.model);
        // One of before, when only the name of the new one was said.
        let of_another = |id: &String| id.starts_with("claude-") && self::model(id) != model;
        let model_id = self.model_id.or(older.model_id).filter(|id| !of_another(id));
        Info {
            model,
            model_id,
            effort: self.effort.or(older.effort),
            context_pct: self.context_pct.or(older.context_pct),
            cost: self.cost.or(older.cost),
            mode: self.mode.or(older.mode),
            rights: self.rights.or(older.rights),
            cwd: self.cwd.or(older.cwd),
        }
    }

    pub fn is_empty(&self) -> bool {
        *self == Info::default()
    }

    /// What the input of a hook says beside its event.
    pub(crate) fn of_hook(input: &Map<String, Value>) -> Info {
        let text = |key: &str| input.get(key).and_then(Value::as_str);
        Info {
            model: text("model").and_then(model),
            model_id: text("model").and_then(model_id),
            effort: input.get("effort").and_then(|effort| effort.get("level")).and_then(Value::as_str).and_then(word),
            mode: text("permission_mode").and_then(mode),
            cwd: text("cwd").filter(|cwd| !cwd.is_empty()).map(PathBuf::from),
            ..Info::default()
        }
    }

    /// What the text says that a status line of `nyx setup` hands to NyX:
    /// `Opus 5.6 · ctx 14% · $0.32 · 5h 23%`. Any of its parts may be missing.
    pub fn of_status_line(text: &str) -> Info {
        let mut info = Info::default();
        for (i, part) in text.split(" · ").map(str::trim).enumerate() {
            if let Some(used) = part.strip_prefix("ctx ") {
                info.context_pct = used.strip_suffix('%').and_then(|used| used.parse::<u32>().ok()).map(percent);
            } else if part.starts_with('$') || part.starts_with("<$") {
                info.cost = word(part);
            } else if i == 0 && !part.ends_with('%') {
                info.model = model(part);
            }
        }
        info
    }
}

pub(crate) fn percent(used: u32) -> u8 {
    used.min(100) as u8
}

pub(crate) fn word(text: &str) -> Option<String> {
    Some(one_line(text, WORD)).filter(|word| !word.is_empty())
}

/// `id` when it can be one: nothing else is to get into a command.
pub(crate) fn model_id(id: &str) -> Option<String> {
    let fits = |b: u8| b.is_ascii_alphanumeric() || b"-_.:/@[]".contains(&b);
    (id.len() <= ID && id.starts_with(|c: char| c.is_ascii_alphanumeric()) && id.bytes().all(fits)).then(|| id.into())
}

/// How a model is called, from its id or its name: `claude-opus-5-6` and
/// `Opus 5.6 (1M context)` are both "Opus 5.6". One of somebody else keeps its id.
pub(crate) fn model(id: &str) -> Option<String> {
    let id = id.split([' ', '[']).next().filter(|first| first.starts_with("claude-")).unwrap_or(id.split(" (").next().unwrap_or(id));
    // What it wrote itself, as that there was an error.
    if id.starts_with('<') {
        return None;
    }
    let Some(rest) = id.strip_prefix("claude-") else { return word(id) };
    let parts: Vec<&str> = rest.split('-').collect();
    let number = |part: &&str| !part.is_empty() && part.len() < 3 && part.bytes().all(|b| b.is_ascii_digit());
    let version: Vec<&str> = parts.iter().copied().filter(|part| number(part)).collect();
    // With a date at its end, or with its version first, as they were called once.
    let name = parts.iter().find(|part| part.starts_with(|c: char| c.is_ascii_alphabetic()))?;
    let mut name: String = name.chars().enumerate().map(|(i, c)| if i == 0 { c.to_ascii_uppercase() } else { c }).collect();
    if !version.is_empty() {
        name = format!("{name} {}", version.join("."));
    }
    word(&name)
}

/// What an agent may do unasked, as words: `bypassPermissions` is "bypass
/// permissions".
pub(crate) fn mode(mode: &str) -> Option<String> {
    let mut words = String::new();
    for c in mode.chars() {
        if c.is_ascii_uppercase() && !words.is_empty() {
            words.push(' ');
        }
        words.push(c.to_ascii_lowercase());
    }
    word(&words.replace("dont ask", "don't ask"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_model_is_called_as_a_person_does() {
        for (id, name) in [
            ("claude-opus-5-6", "Opus 5.6"),
            ("claude-opus-5-6[1m]", "Opus 5.6"),
            ("claude-fable-5-2", "Fable 5.2"),
            ("claude-haiku-4-5-20251001", "Haiku 4.5"),
            ("claude-3-5-sonnet-20241022", "Sonnet 3.5"),
            ("claude-sonnet-6", "Sonnet 6"),
            ("Opus 5.6 (1M context)", "Opus 5.6"),
            ("Sonnet 5.6", "Sonnet 5.6"),
            ("gpt-6.2-sol", "gpt-6.2-sol"),
        ] {
            assert_eq!(model(id).as_deref(), Some(name), "{id}");
        }
        for nothing in ["", "<synthetic>", "claude-", "claude-5"] {
            assert_eq!(model(nothing), None, "{nothing}");
        }
        assert!(model(&"x".repeat(500)).unwrap().chars().count() <= WORD);
    }

    #[test]
    fn a_mode_is_words() {
        for (id, words) in [("default", "default"), ("plan", "plan"), ("acceptEdits", "accept edits"), ("bypassPermissions", "bypass permissions"), ("dontAsk", "don't ask"), ("auto", "auto")] {
            assert_eq!(mode(id).as_deref(), Some(words));
        }
        assert_eq!(mode(""), None);
    }

    #[test]
    fn a_status_line_says_how_full_it_is_and_what_it_cost() {
        let all = Info::of_status_line("Opus 5.6 · ctx 14% · $0.32 · 5h 23% · 7d 41%");
        assert_eq!((all.model.as_deref(), all.context_pct, all.cost.as_deref(), all.effort), (Some("Opus 5.6"), Some(14), Some("$0.32"), None));
        assert_eq!(Info::of_status_line("gpt-6-luna · ctx 104% · 5h 6%"), Info { model: Some("gpt-6-luna".into()), context_pct: Some(100), ..Info::default() });
        assert_eq!(Info::of_status_line("ctx 8% · <$0.01"), Info { context_pct: Some(8), cost: Some("<$0.01".into()), ..Info::default() });
        assert_eq!(Info::of_status_line("5h 23%"), Info::default());
        assert!(Info::of_status_line("").is_empty() && Info::of_status_line("ctx ?%").is_empty());
    }

    #[test]
    fn what_is_newer_goes_over_what_was_known() {
        let old = Info { model: Some("Opus 5.6".into()), effort: Some("high".into()), ..Info::default() };
        let new = Info { model: Some("Haiku 5.5".into()), context_pct: Some(3), ..Info::default() };
        assert_eq!(new.over(old), Info { model: Some("Haiku 5.5".into()), effort: Some("high".into()), context_pct: Some(3), ..Info::default() });
    }

    #[test]
    fn the_transcript_of_codex_knows_its_settings_better_than_its_hooks() {
        let of = |id: &str, mode: &str| Info { model: model(id), model_id: model_id(id), mode: word(mode), ..Info::default() };
        let rights = Some(Rights { approval: Some("never"), ..Rights::default() });
        let read = Info { effort: word("low"), rights, ..of("gpt-6.3-astra", "never") };
        let hook = Info { cwd: Some("/w".into()), ..of("gpt-6.2-sol", "default") };
        let both = hook.clone().over(read.clone());
        assert_eq!(both, Info { cwd: Some("/w".into()), ..read.clone() });
        // Without them the hook counts, as with Claude Code.
        assert_eq!(hook.clone().over(Info { rights: None, ..read.clone() }).mode, hook.mode);
        // The next settings leave nothing of the ones before.
        let next = Info { rights: Some(Rights::default()), ..of("gpt-6-luna", "") };
        assert_eq!(next.clone().over(read), next);
    }

    #[test]
    fn the_id_of_a_model_goes_with_its_name() {
        let of = |id: &str| Info { model: model(id), model_id: model_id(id), ..Info::default() };
        let named = |line: &str| Info::of_status_line(line);
        let id = |info: Info| info.model_id;
        // The status line says the name of the same one, or of another.
        assert_eq!(id(named("Opus 5.6 (1M context) · ctx 3%").over(of("claude-opus-5-6[1m]"))).as_deref(), Some("claude-opus-5-6[1m]"));
        let switched = named("Fable 5.2 · ctx 3%").over(of("claude-opus-5-6"));
        assert_eq!((switched.model.as_deref(), &switched.model_id), (Some("Fable 5.2"), &None));
        // What the transcript says fills it, if it is of that one.
        assert_eq!(id(switched.clone().over(of("claude-fable-5-2"))).as_deref(), Some("claude-fable-5-2"));
        assert_eq!(id(switched.over(of("claude-opus-5-6"))), None);
        // One of somebody else does not say its name.
        let other = "us.anthropic.claude-opus-5-6-v1:0";
        assert_eq!(id(named("Opus 5.6").over(of(other))).as_deref(), Some(other));
    }
}
