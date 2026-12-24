//! The `[voice]` table: how speech becomes text.

use std::ops::RangeInclusive;
use std::path::PathBuf;
use std::time::Duration;

use nyx_voice::{Model, Options, Segments};
use serde::Deserialize;

use super::{path, save_to, with_keys};
use crate::voice::hotkey::{self, Combo};

/// Allowed `pause`, in seconds: what the service takes.
const PAUSE_RANGE: RangeInclusive<f32> = 0.3..=3.0;
/// Allowed `idle`, in seconds. Silence is billed, so it always ends.
const IDLE_RANGE: RangeInclusive<u32> = 5..=3600;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Voice {
    /// A language code such as `vi`; found out from the speech when unset.
    pub language: Option<String>,
    pub model: VoiceModel,
    /// Seconds of silence that end a piece of speech, `PAUSE_RANGE`.
    pub pause: f32,
    /// Seconds without words after which voice turns itself off,
    /// `IDLE_RANGE`.
    pub idle: u32,
    /// The keys that are held to talk from any app, if any.
    #[serde(deserialize_with = "hotkey::setting")]
    pub global: Option<Combo>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
pub enum VoiceModel {
    #[serde(rename = "scribe_v3_live")]
    V3,
    #[serde(rename = "scribe_v2_realtime")]
    V2,
}

impl Default for VoiceModel {
    fn default() -> Self {
        match Options::default().model {
            Model::ScribeV3Live => VoiceModel::V3,
            Model::ScribeV2Realtime => VoiceModel::V2,
        }
    }
}

impl Default for Voice {
    fn default() -> Self {
        Self { language: None, model: VoiceModel::default(), pause: 0.8, idle: 60, global: Some(Combo::DEFAULT) }
    }
}

impl Voice {
    /// Values forced into their ranges, with a warning for each.
    pub(super) fn check(&mut self, warnings: &mut Vec<String>) {
        let (pause, idle) = (self.pause, self.idle);
        if pause.is_nan() {
            self.pause = Self::default().pause;
            warnings.push(format!("voice.pause: not a number; using {}", self.pause));
        } else if !PAUSE_RANGE.contains(&pause) {
            let (min, max) = PAUSE_RANGE.into_inner();
            self.pause = pause.clamp(min, max);
            warnings.push(format!("voice.pause {pause} is outside {min} to {max}; using {}", self.pause));
        }
        if !IDLE_RANGE.contains(&idle) {
            let (min, max) = IDLE_RANGE.into_inner();
            self.idle = idle.clamp(min, max);
            warnings.push(format!("voice.idle {idle} is outside {min} to {max}; using {}", self.idle));
        }
        // The service knows its codes in lowercase.
        if let Some(language) = &mut self.language {
            language.make_ascii_lowercase();
        }
        // Empty means unset. It goes into an address, so only what a code has.
        self.language.take_if(|l| l.trim().is_empty());
        if let Some(bad) = self.language.take_if(|l| l.len() > 16 || !l.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')) {
            warnings.push(format!("voice.language: {bad:?} is not a language code like \"vi\"; the language is detected"));
        }
    }

    pub fn options(&self) -> Options {
        Options {
            model: match self.model {
                VoiceModel::V3 => Model::ScribeV3Live,
                VoiceModel::V2 => Model::ScribeV2Realtime,
            },
            language: self.language.as_deref().map(str::to_ascii_lowercase),
            segments: Segments::Pause(Duration::from_secs_f32(self.pause)),
            idle: Duration::from_secs(self.idle.into()),
        }
    }
}

/// Writes `language` to the config file; "" has it found out from the speech.
pub fn save_voice_language(language: &str) -> Result<(), String> {
    save_language_to(path().ok_or("no home directory")?, language)
}

fn save_language_to(path: PathBuf, language: &str) -> Result<(), String> {
    let value = format!("\"{language}\"");
    save_to(path, "voice", |text| {
        // A file that says nothing of it means that already.
        let mentioned = text.parse::<toml::Table>().map_or(true, |t| {
            t.get("voice").is_some_and(|v| v.as_table().is_none_or(|v| v.contains_key("language")))
        });
        if language.is_empty() && !mentioned {
            return Some(text.to_string());
        }
        with_keys(text, "voice", &[("language", value)])
    })
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;

    #[test]
    fn voice_table() {
        let (cfg, warnings) = parse("");
        assert_eq!((cfg.voice, warnings.len()), (Voice::default(), 0));
        let (cfg, warnings) = parse("[voice]\nlanguage = \"vi\"\nmodel = \"scribe_v2_realtime\"\npause = 1\nidle = 30\n");
        assert!(warnings.is_empty(), "{warnings:?}");
        assert_eq!(cfg.voice, Voice { language: Some("vi".into()), model: VoiceModel::V2, pause: 1.0, idle: 30, ..Voice::default() });
        assert_eq!(parse("[voice]\nlanguage = \"\"\n").0.voice.language, None);
        assert_eq!(parse("[voice]\nlanguage = \"VI\"\n").0.voice.options().language.as_deref(), Some("vi"));
    }

    #[test]
    fn a_bad_voice_value_costs_only_itself() {
        for (line, key) in [
            ("model = \"whisper\"", "voice.model"),
            ("language = \"vi&x=1\"", "voice.language"),
            ("pause = \"long\"", "voice.pause"),
            ("idle = -1", "voice.idle"),
            ("global = \"ctrl+nope\"", "voice.global"),
            ("global = 5", "voice.global"),
        ] {
            let (cfg, warnings) = parse(&format!("cols = 90\n[voice]\n{line}\n"));
            assert_eq!((cfg.cols, cfg.voice), (90, Voice::default()), "{line}");
            assert!(warnings.len() == 1 && warnings[0].starts_with(key), "{warnings:?}");
        }
    }

    #[test]
    fn the_keys_for_any_app_can_be_changed_and_turned_off() {
        let global = |line: &str| {
            let (cfg, warnings) = parse(&format!("[voice]\n{line}\n"));
            assert!(warnings.is_empty(), "{warnings:?}");
            cfg.voice.global
        };
        assert_eq!(global(""), Some(Combo::DEFAULT));
        assert_eq!(global("global = \"cmd+f5\""), Some(Combo { code: 96, modifiers: 1 << 8 }));
        for off in ["global = \"\"", "global = false"] {
            assert_eq!(global(off), None, "{off}");
        }
        assert_eq!(global("global = true"), Some(Combo::DEFAULT));
    }

    #[test]
    fn the_language_is_saved_and_nothing_else_changes() {
        let dir = std::env::temp_dir().join(format!("nyx-config-{}-language", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let path = dir.join("config.toml");
        let read = || std::fs::read_to_string(&path).unwrap();
        let language = |text: &str| parse(text).0.voice.language;
        save_language_to(path.clone(), "").unwrap();
        assert!(!path.exists(), "nothing to say makes no file");
        save_language_to(path.clone(), "ja").unwrap();
        assert_eq!(read(), "[voice]\nlanguage = \"ja\"\n");
        std::fs::write(&path, "cols = 90\n[voice] # mine\nlanguage = \"pt-BR\" # spoken\npause = 1\n\n[glass]\nfill = 1\n").unwrap();
        for code in ["vi", "", "en"] {
            save_language_to(path.clone(), code).unwrap();
            let want = format!("cols = 90\n[voice] # mine\nlanguage = \"{code}\" # spoken\npause = 1\n\n[glass]\nfill = 1\n");
            assert_eq!(read(), want);
            assert_eq!(language(&want).unwrap_or_default(), code);
        }
        std::fs::write(&path, "[voice]\npause = 1\n").unwrap();
        save_language_to(path.clone(), "").unwrap();
        assert_eq!(read(), "[voice]\npause = 1\n");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn voice_numbers_stay_in_their_ranges() {
        for (line, pause, idle) in [
            ("pause = 0.1", 0.3, 60),
            ("pause = 9", 3.0, 60),
            ("pause = inf", 3.0, 60),
            ("pause = nan", 0.8, 60),
            ("idle = 0", 0.8, 5),
            ("idle = 999999", 0.8, 3600),
        ] {
            let (cfg, warnings) = parse(&format!("[voice]\n{line}\n"));
            assert_eq!((cfg.voice.pause, cfg.voice.idle), (pause, idle), "{line}");
            assert_eq!(warnings.len(), 1, "{warnings:?}");
        }
    }

    #[test]
    fn the_session_gets_what_is_set() {
        assert_eq!(Voice::default().options().model, Options::default().model);
        // The names in the file are the service's own.
        for model in Model::ALL {
            let (cfg, warnings) = parse(&format!("[voice]\nmodel = \"{}\"\n", model.id()));
            assert_eq!((cfg.voice.options().model, warnings.len()), (model, 0));
        }
        let o = Voice { language: Some("vi".into()), pause: 1.5, idle: 20, ..Voice::default() }.options();
        assert_eq!((o.language.as_deref(), o.idle), (Some("vi"), Duration::from_secs(20)));
        assert_eq!(o.segments, Segments::Pause(Duration::from_millis(1500)));
    }
}
