//! The `[council]` settings. None of them lets anything happen by itself: whether
//! agents may be woken, and whether NyX commits for a seat, is asked for each
//! Council. Until the surface is there, `preview` says whether there are any at all.

use serde::Deserialize;

pub use nyx_council::Policy;

#[derive(Clone, Debug, PartialEq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Council {
    /// Councils can be started. Anything but a clear `true` is off, and then no folder is
    /// made for them and no thread runs.
    pub preview: bool,
    pub policy: Policy,
    /// What the start offers. Whether NyX may wake at all is asked for each Council.
    pub wake_limit: u32,
    /// Offer a challenge when nobody has tried to break the plan.
    pub suggest_challenge: bool,
    /// Where the worktrees of the seats go.
    pub trees: String,
    /// How many days the talk of a closed one is kept; 0 for ever.
    pub keep_days: u32,
    pub views: Views,
    pub limits: Limits,
}

/// What is shown first in each mode.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Views {
    pub explore: View,
    pub build: View,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum View {
    Talk,
    Plan,
    Evidence,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Deserialize)]
#[serde(default, deny_unknown_fields)]
pub struct Limits {
    /// Of one agent in one topic.
    pub turns: u32,
    /// Of sealed questions about one point.
    pub rounds: u32,
    /// Of work; pauses are not counted.
    pub minutes: u32,
    /// At the same time.
    pub experiments: u32,
}

impl Default for Council {
    fn default() -> Self {
        Self {
            preview: false,
            policy: Policy::Checkpoints,
            wake_limit: nyx_council::WAKES,
            suggest_challenge: true,
            trees: "~/.nyx/trees".into(),
            keep_days: 90,
            views: Views::default(),
            limits: Limits::default(),
        }
    }
}

impl Default for Views {
    fn default() -> Self {
        Self { explore: View::Talk, build: View::Plan }
    }
}

impl Default for Limits {
    fn default() -> Self {
        let budget = nyx_council::Budget::default();
        Self { turns: budget.turns, rounds: budget.rounds, minutes: budget.minutes, experiments: budget.experiments }
    }
}

/// Most wake-ups that a start offers.
const WAKES_MOST: u32 = 1000;

impl Council {
    /// What a start has where the person says nothing else.
    pub fn offers(&self) -> crate::council::Offers {
        let Limits { turns, rounds, minutes, experiments } = self.limits;
        let budget = nyx_council::Budget { turns, rounds, minutes, experiments, ..Default::default() };
        crate::council::Offers { policy: self.policy, wakes: self.wake_limit, budget }
    }

    /// Puts what no Council takes in its bounds.
    pub(super) fn check(&mut self, warnings: &mut Vec<String>) {
        let Limits { turns, rounds, minutes, experiments } = &mut self.limits;
        let all = [
            ("limits.turns", turns, 1, 50),
            ("limits.rounds", rounds, 1, 20),
            ("limits.minutes", minutes, 1, 7 * 24 * 60),
            ("limits.experiments", experiments, 0, 10),
            ("wake_limit", &mut self.wake_limit, 0, WAKES_MOST),
        ];
        for (name, value, least, most) in all {
            let good = (*value).clamp(least, most);
            if good != *value {
                warnings.push(format!("council.{name} {value} is outside {least} to {most}; using {good}"));
                *value = good;
            }
        }
        if self.trees.trim().is_empty() || self.trees.contains('\0') {
            self.trees = Self::default().trees;
            warnings.push(format!("council.trees: no folder; using {}", self.trees));
        }
    }
}

/// Whether Councils can be started, for a program that needs nothing else of the file.
pub fn council_preview() -> bool {
    super::path().and_then(|path| std::fs::read_to_string(path).ok()).is_some_and(|text| is_on(&text))
}

fn is_on(text: &str) -> bool {
    let table = text.parse::<toml::Table>().ok();
    table.is_some_and(|table| table.get("council").and_then(|council| council.get("preview")).and_then(toml::Value::as_bool) == Some(true))
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use super::*;

    #[test]
    fn it_is_off_until_it_is_clearly_on() {
        assert!(!parse("").0.council.preview);
        for off in ["[council]\npreview = 'true'", "[council]\npreview = 1", "council = true", "[council]\npreview = true\n[", "[council]\nPreview = true"] {
            assert!(!parse(off).0.council.preview && !is_on(off), "{off}");
        }
        let (config, warnings) = parse("[council]\npreview = true");
        assert!(config.council.preview && warnings.is_empty() && is_on("[council]\npreview = true"));
    }

    #[test]
    fn everything_else_has_a_default_and_bounds() {
        let (config, warnings) = parse("[council]\npolicy = 'adaptive'\nwake_limit = 5000\ntrees = ''\nkeep_days = 0\n[council.views]\nexplore = 'plan'\n[council.limits]\nturns = 0\nminutes = 30");
        let council = config.council;
        assert_eq!((council.policy, council.wake_limit, council.keep_days), (Policy::Adaptive, 1000, 0));
        assert_eq!((council.views.explore, council.views.build), (View::Plan, View::Plan));
        assert_eq!(council.limits, Limits { turns: 1, minutes: 30, ..Limits::default() });
        assert_eq!(council.trees, "~/.nyx/trees");
        assert_eq!(warnings.len(), 3, "{warnings:?}");
        let (config, warnings) = parse("[council]\npolicy = 'free'\nwakes = true");
        assert_eq!((config.council, warnings.len()), (Council::default(), 2), "there is no switch that allows to wake");
    }
}
